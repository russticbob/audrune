// Audrune's frontend adapter for the unmodified GPL-3.0-or-later Micropolis engine.
// Original engine copyright (C) 1989-2007 Electronic Arts Inc.; see bundled notices.
#include "micropolis.h"
extern "C" {
Micropolis *mayor_create(const char *save, int seed) {
    auto *m = new Micropolis();
    if (!m->loadCity(save)) {
        m->generateSomeCity(seed);
        m->setGameLevelFunds(LEVEL_EASY);
    }
    m->setAutoBudget(true);
    m->setEnableSound(false);
    m->setSpeed(3);
    m->setPasses(1);
    return m;
}
void mayor_destroy(Micropolis *m) { delete m; }
int mayor_tile(Micropolis *m, int x, int y) { return m->getTile(x,y) & LOMASK; }
int mayor_build(Micropolis *m, int tool, int x, int y) {
    if (tool < 0 || tool >= TOOL_COUNT || !m->testBounds(x,y)) return 0;
    return m->doTool(static_cast<EditingTool>(tool), x, y);
}
void mayor_step(Micropolis *m, int passes) {
    m->setPasses(passes);
    m->simTick();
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
int mayor_save(Micropolis *m, const char *file) { return m->saveFile(file); }
}
