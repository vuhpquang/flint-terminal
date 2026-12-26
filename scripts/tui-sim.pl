#!/usr/bin/env perl
# Imitates a full-screen terminal UI that redraws the whole screen 30 times a second, with
# colours, for benchmarks (the heaviest case for the terminal view).
$| = 1;
my ($cols, $rows) = (120, 40);
my $frame = 0;
while (1) {
    my $out = "\e[H";
    for my $r (1 .. $rows) {
        my $shade = 30 + ($r + $frame) % 6;
        $out .= sprintf("\e[%dm%-*s\e[0m\n", $shade, $cols, "row $r frame $frame: the quick brown fox jumps over the lazy dog");
    }
    print $out;
    $frame++;
    select(undef, undef, undef, 1 / 30);
}
