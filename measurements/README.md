# Measurements

What a pencere view changes for a program on a server, measured on 27 and 28 November 2026 against
the two ways a program reaches a terminal today: terminal text (vim, btop), and pictures, where a
browser draws a page on the server and sends what it drew over the Kitty graphics protocol
(terminal-browser). The site's page on performance shows these numbers and reads them from here.

## Setup

|          |                                                                                                                                                                                                                                                                                                              |
| -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Server   | A Raspberry Pi 4 (Cortex-A72, 4 GB, Ubuntu 26.04) on its default settings                                                                                                                                                                                                                                    |
| Client   | A MacBook Pro (M1 Pro). Terminal text and views in bateri 0.34; pictures in kitty 0.51                                                                                                                                                                                                                       |
| Programs | vim 9.1, btop 1.4.6, textpen 0.10.0, toppen 0.3.1, browserpen 0.1.0, terminal-browser 0.13.4                                                                                                                                                                                                                 |
| Wire     | A relay in ssh's `ProxyCommand` counted every byte each way and, on the local network (4 ms), added the round trip. browserpen ran over bateri's own connection: its bytes were counted with `nettop`, and the delay was added on the Pi. The 110 ms run went over a real internet path, with nothing added. |
| Keys     | Keyboard events posted by a script. ssh's keystroke timing obfuscation was off (`ObscureKeystrokeTiming no`), which favours terminal text                                                                                                                                                                    |
| Time     | From the key to the first frame that changed, read at 120 Hz; the median of 10 to 12 presses, in one run                                                                                                                                                                                                     |

## A key, as the round trip grows

A letter typed in a file, from the key to the screen, in milliseconds. The round trip is added to the
local network's 4 ms.

| Round trip added (ms) | vim | textpen |
| --------------------- | --- | ------- |
| 0                     | 45  | 25      |
| 50                    | 102 | 28      |
| 150                   | 200 | 32      |
| 300                   | 353 | 29      |

In vim the key goes to the server and the screen comes back, so every key waits for the trip. In
textpen the terminal draws the letter itself; the program is told afterwards.

## Over the internet

To the Pi over a real internet path, with a round trip of about 110 ms (91 to 142): moving down a row
of the process list, and the monitor left open with nothing pressed.

| Program | Key to screen (ms) | From the server, per key | From the server, a minute left open | Server's processor, left open |
| ------- | ------------------ | ------------------------ | ----------------------------------- | ----------------------------- |
| btop    | 153                | 5.9 KB                   | 804 KB                              | 1.6% of a core                |
| toppen  | 46                 | 1.4 KB                   | 162 KB                              | 5.3% of a core                |

## On a local network

The round trip is about 4 ms, and there is little wait to remove.

| Action                      | Terminal text (ms) | pencere view (ms) |
| --------------------------- | ------------------ | ----------------- |
| A letter typed              | vim, 45            | textpen, 25       |
| A row down the process list | btop, 37           | toppen, 47        |

## What crosses the wire

From the server, for one action. A full screen at a time is the hardest case for pictures; scrolling
line by line was not measured.

| Action                                  | Program                        | From the server |
| --------------------------------------- | ------------------------------ | --------------- |
| A screen down in a web page             | terminal-browser on the server | about 1.2 MB    |
|                                         | browserpen                     | about 4 KB      |
| A page down in a 2,000-line file        | vim                            | 2 KB            |
|                                         | textpen                        | about 40 B      |
| A system monitor left open for a minute | btop                           | 804 KB          |
|                                         | toppen                         | 162 KB          |
| A letter typed                          | vim                            | 0.1 KB          |
|                                         | textpen                        | 0.3 KB          |

The web page is the page of the elements of this repository's site. A page down in textpen sends no
key to the server: the view scrolls itself, and every two seconds or so tells the program where the
cursor is (about 230 B), which the program answers in 55 B. A letter typed in textpen goes to the
program as well, about 0.3 KB, where vim's takes 36 B.

## The server's memory

With the same web page open, and still.

| Program                        | Server's memory |
| ------------------------------ | --------------- |
| terminal-browser on the server | 785 MiB         |
| browserpen                     | 2.8 MiB         |

## Opening a view, and a browser on your own machine

browserpen's first page took 388 KB, the view's own files included. terminal-browser run on your own
machine, fetching through the server (`--ssh`), took 296 KB to open the same page. After that a
screen down sent about 4 KB in browserpen, and from the key to the first frame of the scroll it took
47 ms in browserpen and 55 ms in terminal-browser with `--ssh`.

## In other terminals

A terminal that hosts no view gets pictures from the same program: textpen falls back to drawing its
interface and sending it over the Kitty graphics protocol. In kitty, nearby, a letter then took 68 ms
in textpen and 37 ms in vim, and about 14 KB. browserpen's pages also need bateri's own connection to
the server; over a plain ssh they do not open.

## What crossed the wire, recorded

`captures/` holds what crossed the wire for one page down, recorded with `script -r`: vim's answer
(`vim-pagedown.bin`), the first 4,200 bytes of terminal-browser's answer run on the Pi over ssh, in
kitty (`terminal-browser-pagedown.bin`), and the answer of textpen's program to its
view (`textpen-pagedown.frame`).
