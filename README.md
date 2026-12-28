# minos

A small operating system that starts from a USB stick and gives you eleven commands to type. It has
its own bootloader and its own kernel, both written in Rust, and it is made to be read: the comments
in the code explain how an operating system works.

It runs on a 64-bit Intel or AMD PC that starts with UEFI, as nearly all PCs since 2012 do. On a Mac
you try it in an emulator, a program that imitates such a PC.

## Install the tools

You need these to build and start minos on a Mac:

1. **Rust**, version 1.100 or later. Open [rustup.rs](https://rustup.rs), copy the one-line command
   into Terminal and accept the default choice. Then open a new Terminal window.
2. **Rust's add-ons for PC programs:**

   ```
   rustup target add x86_64-unknown-uefi x86_64-unknown-none
   ```

3. **QEMU**, the emulator. Install Homebrew from [brew.sh](https://brew.sh), then:

   ```
   brew install qemu
   ```

Only the checks at the end of this page need more: **Python 3** and **Git**, both from
`xcode-select --install`, and Rust's own **Clippy** and **rustfmt**, from
`rustup component add clippy rustfmt`.

## Build it

In this folder:

```
cargo run build
```

This writes `image/minos.img`, the exact contents of a USB stick that starts minos.

## Start it

```
cargo run start
```

A window opens with a PC in it, and in a few seconds minos shows its prompt. Click into the window to
type. If the window then keeps your mouse pointer, press Control, Option and G together to free it.
To close the window, type `shutdown`.

Words after `start` go to the emulator. For example, `cargo run start -m 4G` starts a PC with 4 GB of
memory.

## Commands

| Command | What it does |
|---|---|
| `clear` | Clear the screen |
| `echo` | Print the words typed after it |
| `help` | List every command |
| `history` | List the commands typed so far |
| `cpu` | Show the processor's maker and model |
| `date` | Show the date and time |
| `devices` | List the devices inside this PC |
| `memory` | Show total, used and free memory |
| `uptime` | Show how long minos has been running |
| `reboot` | Restart this PC |
| `shutdown` | Switch this PC off |

The up and down arrows bring back earlier commands.

## See a crash

```
cargo run crash-test
```

This builds a second image, `image/minos-crash-test.img`, and starts it. It is the same minos with
one more command, `crash`, which breaks minos on purpose. The screen then says what went wrong:

| Type | What happens |
|---|---|
| `crash` | Nothing breaks. It lists the three choices. |
| `crash code` | minos's own code fails. The screen names the source file and the line. |
| `crash memory` | minos uses memory it must not touch. The screen names the address. |
| `crash stack` | minos runs out of stack, where a program keeps track of unfinished work. |

After a crash minos does nothing more, not even `shutdown`. Close the emulator's window, and start
again to try the next one.

## Put it on a USB stick

**This erases everything on the stick.** minos itself never writes to a disk, neither the stick nor
the PC's own.

1. Plug the stick into the Mac. Find its number:

   ```
   diskutil list external
   ```

   Look for the size of your stick. Its name is `/dev/disk` and a number, such as `/dev/disk4`. If
   you are not certain which one it is, stop here: the next step erases whatever disk you name.
2. Write the image to it. Put your number in place of `N` each time, and mind the `r` in `rdisk`:

   ```
   diskutil unmountDisk /dev/diskN
   sudo dd if=image/minos.img of=/dev/rdiskN bs=4m
   ```

   The Mac may then say that it cannot read the disk. That is expected; choose Eject. If it says
   nothing, eject the stick yourself before you pull it out: `diskutil eject /dev/diskN`.
3. **On a Windows laptop, first have your BitLocker recovery key ready.** Windows may ask for it
   after the next step. You find it at [aka.ms/myrecoverykey](https://aka.ms/myrecoverykey).
4. Turn **Secure Boot** off in the laptop's firmware settings, since minos is not signed. You reach
   them with a key pressed right after switching on, often F2, F10 or Delete.
5. Start the laptop from the stick. The key for choosing it is often F12, F9 or Esc.
6. When you are done, type `shutdown`, take the stick out and **turn Secure Boot back on**.

The laptop's built-in keyboard may not work: some newer laptops connect it in a way minos does not
support. USB keyboards do not work either.

## How it is put together

| Folder | What is in it |
|---|---|
| `bootloader` | The program the PC's firmware starts. It loads the kernel. |
| `kernel` | minos itself: the drivers, the prompt and the commands. |
| `shared` | What both need, and everything that touches no hardware. |
| `build-tool` | Runs on the Mac: builds the image and starts the emulator. |
| `proof` | The checks. |

A good place to start reading is `kernel/src/main.rs`.

## Check it

```
python3 proof/verify.py
```

This builds minos in a fresh folder, starts it in emulators without a window, types on their
keyboards and reads their screens. `python3 proof/verify.py --list` names every check.

## The font

minos draws its letters with the Spleen font, version 2.3.0, by Frederic Cambus:
<https://github.com/fcambus/spleen>. Its licence:

```
Copyright (c) 2018-2026, Frederic Cambus
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

  * Redistributions of source code must retain the above copyright
    notice, this list of conditions and the following disclaimer.

  * Redistributions in binary form must reproduce the above copyright
    notice, this list of conditions and the following disclaimer in the
    documentation and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS
BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR
CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF
SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS
INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN
CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE)
ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE
POSSIBILITY OF SUCH DAMAGE.
```
