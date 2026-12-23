// Audrune's frontend adapter for the unmodified GPL-3.0-or-later Micropolis engine.
// Original engine copyright (C) 1989-2007 Electronic Arts Inc.; see bundled notices.
#include "micropolis.h"
#include <cstring>

// The manual-budget callback fires just before the engine books annual
// revenue and spending. Apply the new effectiveness after simTick returns.
static void budget_callback(Micropolis *, void *data, const char *name, const char *, va_list) {
    if (std::strcmp(name, "showBudgetAndWait") == 0) *static_cast<bool *>(data) = true;
}
extern "C" {
Micropolis *mayor_create(const char *save, int seed) {
    auto *m = new Micropolis();
    if (!m->loadCity(save)) {
        m->generateSomeCity(seed);
        m->setGameLevelFunds(LEVEL_EASY);
    }
    // The terminal budget screen sets funding percentages. The upstream
    // auto-budget path records full spending even for reduced percentages.
    // Its manual path applies the chosen amounts at annual tax collection.
    m->callbackData = new bool(false);
    m->callbackHook = budget_callback;
    m->setAutoBudget(false);
    m->setEnableSound(false);
    m->setSpeed(3);
    m->setPasses(1);
    return m;
}
void mayor_destroy(Micropolis *m) {
    m->callbackHook = nullptr;
    delete static_cast<bool *>(m->callbackData);
    m->callbackData = nullptr;
    delete m;
}
int mayor_tile(Micropolis *m, int x, int y) { return m->getTile(x,y) & LOMASK; }
int mayor_build(Micropolis *m, int tool, int x, int y) {
    if (tool < 0 || tool >= TOOL_COUNT || !m->testBounds(x,y)) return 0;
    return m->doTool(static_cast<EditingTool>(tool), x, y);
}
void mayor_step(Micropolis *m, int passes) {
    m->setPasses(passes);
    m->simTick();
    auto *collected = static_cast<bool *>(m->callbackData);
    if (*collected) { m->updateFundEffects(); *collected = false; }
    m->animateTiles();
}
void mayor_stats(Micropolis *m, int *values) {
    values[0] = m->totalFunds;
    values[1] = m->cityPop;
    values[2] = m->cityYear;
    values[3] = m->cityMonth;
    values[4] = m->cityTax;
    float r,c,i; m->getDemands(&r,&c,&i);
    values[5] = int(r * 100); values[6] = int(c * 100); values[7] = int(i * 100);
}
void mayor_tax(Micropolis *m, int change) {
    int tax = m->cityTax + change;
    m->setCityTax(tax < 0 ? 0 : (tax > 20 ? 20 : tax));
}
// Read last assessed costs and actual service spending from the engine.
static int percent(float value) {
    if (!(value >= 0.0f)) return 0;
    if (value >= 1.0f) return 100;
    return int(value * 100.0f + 0.5f);
}
void mayor_budget(Micropolis *m, int *v) {
    v[0] = m->taxFund;
    v[1] = m->roadFund; v[2] = m->fireFund; v[3] = m->policeFund;
    v[4] = percent(m->roadPercent); v[5] = percent(m->firePercent); v[6] = percent(m->policePercent);
    v[7] = m->roadSpend; v[8] = m->fireSpend; v[9] = m->policeSpend;
}
void mayor_funding(Micropolis *m, int service, int change) {
    float *p = service == 0 ? &m->roadPercent : service == 1 ? &m->firePercent : service == 2 ? &m->policePercent : nullptr;
    if (!p) return;
    int next = percent(*p) + change;
    *p = (next < 0 ? 0 : next > 100 ? 100 : next) / 100.0f;
    m->mustDrawBudget = 1;
}
void mayor_report(Micropolis *m, int *v) {
    v[0] = m->cityScore; v[1] = m->cityYes;
    v[2] = m->crimeAverage; v[3] = m->pollutionAverage;
    v[4] = m->trafficAverage; v[5] = m->landValueAverage;
    v[6] = m->poweredZoneCount; v[7] = m->unpoweredZoneCount;
}
int mayor_save(Micropolis *m, const char *file) { return m->saveFile(file); }
}
