#!/usr/bin/env perl
# Imitates an agent session for benchmarks: bursts of output (about 50 lines a second for three
# seconds), then five seconds of quiet, forever. Used by scripts/bench.sh through FLINT_BENCH_CMD.
$| = 1;
while (1) {
    for my $i (1 .. 150) {
        printf("\e[2K\r* step %d: reading files and editing code\n", $i);
        select(undef, undef, undef, 0.02);
    }
    select(undef, undef, undef, 5);
}
