# Concept sheets for the page

The page follows the second of these three drawings. All show the same moment: `(\w+)@(\w+)\.com` on `mail ada@lovelace.com now`,
sixteen characters read, `e` next. Five threads are alive. Nine table moves have been
worked out, seven were already there, and so is the next one.

Each sheet is an HTML file with a picture at 1440x900 and one at 390x844. On the phone
the table is cut off or below the fold, and the race is always below it; open the HTML
to scroll. The buttons don't do anything.

## A. The line map (`a-line-map`)

States are stations, threads are numbered trains and groups are fare zones. The DFA is a
timetable: one row per set of stations, one column per kind of letter.

- Strong: everyone can read a line map, and "already in the table" is a filled cell in a real table. The phone version is a clean strip.
- Weak: it shows only the current step. This route was laid out by hand, and nested groups or a ten-way alternation need an automatic layout that will rarely look this good.

## B. The strip chart (`b-strip-chart`)

The text runs along one axis and the pattern down the other, so every thread is a line and
the whole run is one picture. A DFA box is one column of that chart, so a repeat is
visible as the same column again.

- Strong: shows where threads start, split and die, not only where they are. Layout is a grid, so any pattern can be drawn from the traces as they are. The phone version turns the paper and still fits the run.
- Weak: densest of the three, and it takes a moment to learn. A pattern with forty states or a long text has to scroll, and jumps in a branching pattern will cross lanes.

## C. Many fingers (`c-many-fingers`)

The machine is the pattern itself, in huge type, read with several fingers at once. The
DFA is a list of grips, and the race is against one finger that keeps going back.

- Strong: quickest to understand, because there is no graph to learn. It also explains why the race ends the way it does.
- Weak: long patterns shrink or wrap, and `a{3}` or `(?i)` puts several states on one piece of pattern. It has no history. Letters on the phone are 28px wide, too narrow to tap one by one.

## Ranking

1. **B.** It is the only one that shows the run instead of a step, it needs no layout algorithm, and it is the best on a phone.
2. **C.** The best first impression and the best words. Its finger wording and lit pattern could sit above B's chart.
3. **A.** The friendliest picture, but it depends most on this one tidy pattern.

## What is real

`run.js` holds the run, worked out by a small simulator before the engine existed and
laid out like `PikeTrace` and `DfaTrace`. The browser times were measured once in
headless Chromium. "Under 0.1 ms" for regex-lens was a guess on a drawing. The page
measures it.

## Fonts

All under the SIL Open Font License 1.1, Latin subsets from Fontsource: Hammersmith One
(Sorkin Type), Cabin, Overpass Mono, B612, IBM Plex Mono, Martian Mono and
Archivo. Copyright lines and the licence are in `fonts/OFL.txt`.

## D. Teaching it (`D-learn.png`)

Drawn later, when the page turned out to need a way in. Left: one lesson at a time with a
guess first. Middle: every rule on one scroll. Right: any pattern in plain words. The page
uses the left and the right one. The middle one lives on as the list under the lessons.
