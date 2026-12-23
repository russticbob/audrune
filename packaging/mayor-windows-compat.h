// Micropolis assumes the Windows compiler supplies unqualified min/max.
// Modern MinGW C++ does not. Import the equivalent standard functions.
#pragma once
#include <algorithm>
using std::min;
using std::max;
