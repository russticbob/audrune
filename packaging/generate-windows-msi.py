#!/usr/bin/env python3
"""Generate a per-user WiX MSI manifest from the complete Windows staging tree."""
import argparse
import hashlib
import re
import uuid
from pathlib import Path
from xml.etree import ElementTree as ET

NS = "http://wixtoolset.org/schemas/v4/wxs"
UI = NS + "/ui"
ET.register_namespace("", NS)
ET.register_namespace("ui", UI)

# Keep the upgrade family and component identities stable between releases.
UPGRADE = uuid.UUID("914fbd1d-30e3-4a8c-9f6e-ca0ff442c99d")
REG = r"Software\Audrune\Installer"
REQUIRED = (
    "audrune.exe", "LICENSE", "README.md", "assets/demo/audrune-demo.flac",
    "assets/freedoom/prboom_libretro.dll", "assets/mayor/mayor_core.dll",
    "assets/goingup/tower.exe", "assets/choochoo/openttd.exe",
    "assets/choochoo/baseset/opengfx-7.1/opengfx.obg",
)

def node(parent, tag, **attrs):
    return ET.SubElement(parent, f"{{{NS}}}{tag}", attrs)

def ident(prefix, path):
    return prefix + hashlib.sha256(path.casefold().encode("utf-8")).hexdigest()[:30]

def guid(key):
    return str(uuid.uuid5(UPGRADE, key.casefold()))

def marker(component, name):
    node(component, "RegistryValue", Root="HKCU", Key=REG, Name=name,
         Type="integer", Value="1", KeyPath="yes")

def rtf_license(text):
    # GPL text is ASCII, but escape RTF's reserved characters and UTF-16 units.
    out = [r"{\rtf1\ansi\deff0{\fonttbl{\f0 Segoe UI;}}\f0\fs20 "]
    for c in text:
        if c in r"\{}":
            out.append("\\" + c)
        elif c == "\n":
            out.append("\\par\n")
        elif ord(c) > 127:
            for i in range(0, len(c.encode("utf-16le")), 2):
                n = int.from_bytes(c.encode("utf-16le")[i:i+2], "little", signed=True)
                out.append(fr"\u{n}?")
        else:
            out.append(c)
    return "".join(out) + "}"

def generate(stage, version, output, icon):
    for name in REQUIRED:
        if not (stage / name).is_file():
            raise SystemExit(f"Missing required Windows package file: {name}")
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise SystemExit("MSI version must have three numeric parts")
    major, minor, build = map(int, version.split("."))
    if major > 255 or minor > 255 or build > 65535:
        raise SystemExit("MSI version outside the supported range")
    output.parent.mkdir(parents=True, exist_ok=True)
    license_rtf = output.with_suffix(".rtf")
    license_rtf.write_text(rtf_license((stage / "LICENSE").read_text(encoding="utf-8")), encoding="ascii")
    root = ET.Element(f"{{{NS}}}Wix")
    package = node(root, "Package", Name="Audrune", Manufacturer="Audrune",
                   Version=version, UpgradeCode=str(UPGRADE), Scope="perUser",
                   InstallerVersion="500", Compressed="yes")
    # Allow preview rebuilds with the same app version; a higher numerical
    # version still cannot be replaced by an older one.
    node(package, "MajorUpgrade", Schedule="afterInstallInitialize",
         AllowSameVersionUpgrades="yes",
         DowngradeErrorMessage="A newer version of Audrune is already installed.")
    node(package, "MediaTemplate", EmbedCab="yes", CompressionLevel="high")
    node(package, "Icon", Id="AudruneIcon", SourceFile=str(icon))
    node(package, "Property", Id="ARPPRODUCTICON", Value="AudruneIcon")
    node(package, "Property", Id="ARPURLINFOABOUT", Value="https://github.com/russticbob/audrune")
    node(package, "Property", Id="ARPNOMODIFY", Value="1")
    node(package, "WixVariable", Id="WixUILicenseRtf", Value=str(license_rtf))
    ET.SubElement(package, f"{{{UI}}}WixUI", Id="WixUI_Minimal")
    local = node(package, "StandardDirectory", Id="LocalAppDataFolder")
    programs = node(local, "Directory", Id="UserPrograms", Name="Programs")
    install = node(programs, "Directory", Id="INSTALLFOLDER", Name="Audrune")
    menu = node(package, "StandardDirectory", Id="ProgramMenuFolder")
    refs = []

    # One stable component per directory, plus a separate registry-keyed
    # component for PATH and the menu shortcut. Per-user MSI components use
    # HKCU key paths (ICE38/43); remove only package-owned empty folders.
    def harvest(folder, directory):
        rel = folder.relative_to(stage).as_posix()
        cid = ident("C_", rel)
        comp = node(directory, "Component", Id=cid, Guid=guid("directory/" + rel))
        refs.append(cid)
        marker(comp, cid)
        node(comp, "RemoveFolder", Id=ident("R_", rel), On="uninstall")
        seen = set()
        for item in sorted(folder.iterdir(), key=lambda p: p.name.casefold()):
            if item.name.casefold() in seen:
                raise SystemExit(f"Case-insensitive filename conflict: {item}")
            seen.add(item.name.casefold())
            if item.is_symlink():
                raise SystemExit(f"Unexpected symbolic link in Windows payload: {item}")
            if item.is_file():
                rp = item.relative_to(stage).as_posix()
                node(comp, "File", Id=ident("F_", rp), Name=item.name, Source=str(item))
            elif item.is_dir():
                rp = item.relative_to(stage).as_posix()
                sub = node(directory, "Directory", Id=ident("D_", rp), Name=item.name)
                harvest(item, sub)
            else:
                raise SystemExit(f"Unexpected file type: {item}")
    harvest(stage, install)
    # Windows Installer requires a cleanup row for custom user directories.
    # RemoveFolder only removes an empty folder; other applications are safe.
    path = node(install, "Component", Id="UserPath", Guid=guid("user-path"))
    marker(path, "UserPath")
    node(path, "RemoveFolder", Id="RemoveEmptyPrograms", Directory="UserPrograms", On="uninstall")
    node(path, "Environment", Id="AudrunePath", Name="PATH", Value="[INSTALLFOLDER]",
         Action="set", Part="last", System="no", Permanent="no")
    refs.append("UserPath")
    shortcut = node(menu, "Component", Id="StartMenuShortcut", Guid=guid("start-menu"))
    marker(shortcut, "StartMenuShortcut")
    node(shortcut, "Shortcut", Id="AudruneStartMenu", Name="Audrune",
         Description="Audrune - local music player", Icon="AudruneIcon",
         Target=r"[System64Folder]WindowsPowerShell\v1.0\powershell.exe",
         Arguments=r"""-NoLogo -NoProfile -Command "& '.\audrune.exe'" """.rstrip(),
         WorkingDirectory="INSTALLFOLDER", Advertise="no")
    refs.append("StartMenuShortcut")
    feature = node(package, "Feature", Id="Complete", Title="Audrune", Level="1")
    for cid in refs:
        node(feature, "ComponentRef", Id=cid)
    ET.indent(root)
    ET.ElementTree(root).write(output, encoding="utf-8", xml_declaration=True)
    print(f"Prepared complete MSI manifest: {len(refs)} components")

if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--stage", type=Path, required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--icon", type=Path, required=True)
    args = parser.parse_args()
    generate(args.stage.resolve(), args.version, args.output.resolve(), args.icon.resolve())
