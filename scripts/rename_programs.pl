#!/usr/bin/perl
# The text engine of scripts/rename-programs.sh (read that script first).
#
#   rename_programs.pl rewrite|scan FILE...      (reads the settings from the environment, below)
#
#   PAIRS        "old=new;old=new": program names to rewrite (rewrite), or retired names to find (scan)
#   STRICT       "name,name": names that are also crate names (theta-desktop, ...): `scan` reports only
#                their command forms (`theta-desktop --help`, target/release/theta-desktop, "theta-desktop: ...")
#   CLI_OLD/NEW  the command-line program's old and new name ("theta"): rewritten only where it is plainly the
#                command (`$ theta ...`, `Usage: theta`, a backticked `theta ops`, target/release/theta, indented
#                `theta solve` lines of code blocks)
#   SUBCMDS      the CLI's subcommands, space separated (from the golden help_main.txt)
#
# A name is a program name unless it is a crate name: not after `crates/`, `-p `, `--package `, `--exclude `,
# `crate `, not before ` crate` / ` = ` (a dependency), not inside a path or `.theta-release`-style data folder
# (a dot before it), not in a crate list written with `|`, not in the first cell of a markdown crate table.
use strict; use warnings;
my ($mode, @files) = @ARGV;
my %pairs = map { split /=/, $_, 2 } grep { length } split /;/, ($ENV{PAIRS} // '');
my %strict = map { $_ => 1 } grep { length } split /,/, ($ENV{STRICT} // '');
my ($cli_old, $cli_new) = ($ENV{CLI_OLD} // '', $ENV{CLI_NEW} // '');
my $subcmds = join '|', map { quotemeta } grep { length } split ' ', ($ENV{SUBCMDS} // '');
my $changed = 0; my $hits = 0;

sub name_re {
  my ($old) = @_;
  my $o = quotemeta $old;
  return qr/(?:(?<![\w.\-])|(?<=CARGO_BIN_EXE_))(?<!crates\/)(?<!-p )(?<!--package )(?<!--exclude )(?<!-p', ')(?<!crate )(?<!compile `)(?<!\|)$o(?![\w\-\/]|\s+crate\b|\s=\s|'s crate|\|)/;
}
sub command_form {
  my ($old) = @_;
  my $o = quotemeta $old;
  return qr/(?:(?<=\/release\/)|(?<=\/debug\/)|(?<=fast-test\/)|(?<=CARGO_BIN_EXE_)|(?<=")|(?<=\$)|(?<=^))$o(?:\.exe\b|(?=: )|(?=\s+(?:http|mcp|--?[a-z])))|(?<![\w.\-\/])(?<!-p )(?<!--package )(?<!--exclude )$o(?=\s+(?:http|mcp|--[a-z]))/;
}
my %re = map { $_ => name_re($_) } keys %pairs;
my %cf = map { $_ => command_form($_) } keys %strict;

for my $file (@files) {
  open my $in, '<', $file or next;
  binmode $in; local $/; my $text = <$in>; close $in;
  next unless defined $text && $text !~ /\0/;
  my $orig = $text;
  my @lines = split /(?<=\n)/, $text;
  for my $i (0 .. $#lines) {
    my $l = $lines[$i];
    for my $old (sort { length $b <=> length $a } keys %pairs) {
      next if index($l, $old) < 0;
      next if $l =~ /^\| \d \| /;                                  # a row of the architecture layer table (crate lists)
      next if $l =~ /^\|[^|]*\|\s*\x60\Q$old\E\x60\s*\|/;          # a crate table row
      if ($mode eq 'scan') {
        my $r = $strict{$old} ? $cf{$old} : $re{$old};
        while ($l =~ /$r/g) { $hits++; my $ln = $i + 1; chomp(my $t = $l); $t = substr($t, 0, 140); print "$file:$ln: retired name $old: $t\n"; last }
      } else {
        $l =~ s/$re{$old}/$pairs{$old}/g;
      }
    }
    if ($mode eq 'rewrite' && length $cli_old && $cli_old ne $cli_new) {
      my $c = quotemeta $cli_old;
      $l =~ s/^(\$ )$c(?=\s|$)/$1$cli_new/;
      $l =~ s/(Usage: )$c(?=\s)/$1$cli_new/;
      $l =~ s/(?<=\/release\/)$c(?![\w\-.])/$cli_new/g;
      $l =~ s/(?<=\/fast-test\/)$c(?![\w\-.])/$cli_new/g;
      $l =~ s/(?<=findbin )$c(?![\w\-.])/$cli_new/g;
      $l =~ s/(\x60[^\x60\n]*\x60)/my $s = $1; $s =~ s{^\x60$c(?=[\s\x60])}{\x60$cli_new}; $s =~ s{(?<=\s)$c(?= (?:--?[a-z]|(?:$subcmds)\b))}{$cli_new}g if length $subcmds; $s/ge;
      $l =~ s/^(\s{2,}|\s*\#\s+)$c(?= (?:--?[a-z]|(?:$subcmds)\b))/$1$cli_new/ if length $subcmds;
      $l =~ s/\btheta (?=\$cmd)/$cli_new /g if $cli_old eq 'theta';
    }
    $lines[$i] = $l;
  }
  $text = join '', @lines;
  if ($mode eq 'rewrite' && $text ne $orig) {
    open my $out, '>', $file or die "$file: $!"; binmode $out; print $out $text; close $out; $changed++;
    print "rewrote $file\n";
  }
}
print STDERR ($mode eq 'scan' ? "$hits stale program names\n" : "$changed files rewritten\n");
exit($mode eq 'scan' && $hits ? 1 : 0);
