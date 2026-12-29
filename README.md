# minos

**A small operating system, written from scratch in Rust.**

There is no Linux underneath, nor any other system. A PC starts minos straight from a USB stick: its
own bootloader loads its own kernel, which draws every letter on the screen itself and has its own
drivers for USB and PS/2 keyboards. Then you have a prompt and eleven commands, which show the
processor, the memory, the devices inside the PC and more.

If you have ever wondered what happens between switching a PC on and typing the first letter, this
code is for you. Every source file opens by saying what it is for, and the comments explain the ideas
in plain words. Ready-made libraries are used only for definitions of the firmware and the hardware,
and for processor instructions.

<img src="pictures/minos.gif" width="640" alt="minos on a dark red screen. After its opening words, someone types help, which lists the eleven commands, then echo Hello, World!, cpu, memory and devices. Each answer appears right below its command. At the end, reboot restarts the PC. The emulator's firmware shows its own screen for a moment, and then minos is back at its opening screen.">

*minos in QEMU, an emulator: a program that imitates a PC. Recorded as it ran, at its real speed. The
black screen with the TianoCore logo, just before it begins again, is the emulator's own firmware.*

- **Try it on a Mac.** [Install the tools](#install-the-tools), [get the code](#get-the-code) with
  `git clone`, then type `cargo run build` and `cargo run start` in its folder. More under
  [Build it](#build-it) and [Start it](#start-it).
- **Start a real PC with it.** [Put it on a USB stick](#put-it-on-a-usb-stick). That erases the
  stick, so read the steps first.
- **Read the code.** Begin with [`kernel/src/main.rs`](kernel/src/main.rs), the start of the kernel.
  [How it is put together](#how-it-is-put-together) names the other parts.

minos is made for 64-bit Intel and AMD PCs that start with UEFI, as nearly all PCs since 2012 do. One
real PC has been tried so far, a Lenovo Legion Pro 5 laptop. There the laptop's own keyboard, a USB
one inside, and all the commands work.

## Install the tools

You need these to get, build and start minos on a Mac:

1. **Git** and Apple's other command line tools. Type this in Terminal and choose Install:

   ```
   xcode-select --install
   ```

   If it says that they are already installed, go on.
2. **Rust**, version 1.100 or later. Open [rustup.rs](https://rustup.rs), copy the one-line command
   into Terminal and accept the default choice. Then open a new Terminal window.
3. **Rust's add-ons for PC programs:**

   ```
   rustup target add x86_64-unknown-uefi x86_64-unknown-none
   ```

4. **QEMU**, the emulator. Install Homebrew from [brew.sh](https://brew.sh). If its installer ends
   with commands under `Next steps`, run those too: they let Terminal find `brew`. Then:

   ```
   brew install qemu
   ```

Only the checks and the recording near the end of this page need more: **Python 3**, which comes with
Apple's tools above, and, for the checks, Rust's own **Clippy** and **rustfmt**, from
`rustup component add clippy rustfmt`.

## Get the code

```
git clone https://github.com/pradeep-mishra/minos.git
cd minos
```

This makes a folder called `minos` and goes into it. Type all further commands there.

## Build it

```
cargo run build
```

In a new Terminal window, go back to the folder first: type `cd` and a space, drag the folder `minos`
onto the window and press Enter.

The first time, this needs the internet. It ends with `The image is ready:` and the place of
`image/minos.img`, the exact contents of a USB stick that starts minos.

Build again whenever the code has changed, by your hand or by `git pull`. `cargo run start` does not
build: it starts the image as it is.

## Start it

```
cargo run start
```

A window opens with a PC in it, and in a few seconds minos shows its prompt. Click into the window to
type. If the window then keeps your mouse pointer, press Control, Option and G together to free it.
To close the window, type `shutdown`.

If you see no window, it may be behind the others: press Command and Tab, or click it in the Dock.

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

Seven of them in use. The number is minos's own count; you type what comes after `>`.

```
    1 > echo Hello, World!
        Hello, World!

    2 > cpu
        Maker  AMD
        Model  QEMU Virtual CPU version 2.5+

    3 > memory
        Total   255 MB
        Used      7 MB
        Free    248 MB

    4 > devices
        Position  Maker  Device  Kind
        00:00.0   8086   29c0    Host bridge
        00:01.0   1234   1111    Display, VGA
        00:02.0   1b36   000d    USB controller
        00:1f.0   8086   2918    ISA bridge
        00:1f.3   8086   2930    SMBus controller
        5 devices

    5 > date
        2026-12-28 23:43:17

    6 > uptime
        0 hours, 0 minutes, 23 seconds

    7 > history
    1   echo Hello, World!
    2   cpu
    3   memory
    4   devices
    5   date
    6   uptime
    7   history
```

In `devices`, Position is where the device is connected inside the PC. Maker and Device are code
numbers: each maker has its own, such as `8086` for Intel, and gives one to each of its devices.

The other four:

- `help` shows the list above.
- `clear` leaves only the prompt, at the top of the screen.
- `reboot` says `Restarting this PC.` and minos starts afresh, with an empty history.
- `shutdown` says `Switching this PC off.` and the emulator's window closes.

Both also say what to do if nothing happens: hold the power button until the PC switches off. After
`reboot`, then switch it on again.

Good to know:

- Commands are lower case.
- minos expects a US keyboard. On another one, some keys type a different character.
- A line holds 200 characters. `history` keeps the latest 100 commands.

## Type on a USB keyboard

```
cargo run start -device usb-kbd
```

This starts minos in a PC with a USB keyboard. What you type in the window then goes to that one.

Which USB keyboards work, on a real PC too:

- Those that offer the simple form of data every PC's firmware understands ("boot protocol"), as
  nearly all do.
- Plugged into the PC or into a USB hub, with up to five hubs in a row. The PC needs a USB 3
  controller, the usual kind since about 2015.
- There when minos starts, or plugged in while it runs: it types within 2 seconds. You can also pull
  one out at any time. The line you are typing stays as it is.
- Several at once, and together with a built-in PS/2 keyboard. Caps Lock counts for all of them, and
  every USB keyboard shows it on its light.

Hubs, plugging in and the light have only been tried in the emulator so far, not on a real PC.

A laptop's own keyboard may be of either kind, USB or PS/2. minos says nothing about keyboards when
all is well. If something is wrong, one of two messages stands above the first prompt:

| Message | What to do |
|---|---|
| `minos found no keyboard it can use.` | Plug a USB keyboard into the PC. It works without a restart. |
| `minos could not make a USB keyboard ready.` | Switch the PC off and on again. If the message comes back, start the USB test copy, as below, to see why. Other keyboards may still work. |

The second message can also begin with `minos could not make a USB device ready.` or
`minos could not start a USB controller.` A keyboard may be behind either, and the advice is the same.

### Try a hub, and plugging in while minos runs

```
cargo run start -monitor stdio -device usb-hub,id=hub,port=2 -device usb-kbd,port=2.1
```

This PC has a USB hub with a keyboard on it. Type something in minos's window. Then go back to
Terminal, which now takes orders for the emulator, one after each `(qemu)`:

| Type in Terminal | What it does |
|---|---|
| `device_add usb-kbd,id=second,port=3` | Plugs a second keyboard in. What you type in the window now goes to that one. |
| `device_del second` | Pulls it out. The first one gets your keys again. |
| `device_del hub` | Pulls the hub out, and its keyboard with it. Your keys go to the PC's PS/2 keyboard. |
| `device_add usb-hub,id=hub,port=2` | Plugs a hub in again, |
| `device_add usb-kbd,port=2.1` | and a keyboard into its port 1. |

In between, type in the window, and see that minos goes on where it was.

## See what minos finds on USB

```
cargo run usb-test
```

This builds an image of its own, `image/minos-usb-test.img`, and starts it. In place of the prompt,
this USB test copy shows on one screen each step minos takes on USB, and how far each device came. You
need no keyboard for it. To try it with one, add `-device usb-kbd` to the command.

When a keyboard does not work on a real PC, this is how to find out why:

1. Put the test copy on a stick as in "Put it on a USB stick", with `minos-usb-test.img` in place of
   `minos.img`.
2. Start the PC from the stick. Wait for `minos has finished looking.`, half a minute at most. If it
   never comes, go on all the same: the row `Now` names the step where minos stopped.
3. Photograph the whole screen.
4. Press the A key three times on the keyboard you want to use, and photograph the screen again.
   That keyboard's row then says `6 times`: pressing a key counts once, and letting it go once more.
5. Hold the power button until the PC goes dark. In the emulator, press Control and C in Terminal.

What stands out on the screen, with a `>` before it, is what failed or where minos is. Under
`Result`, each device is one of these:

| Result | Meaning |
|---|---|
| `Ready as a keyboard` | It types. Its row further down counts what comes from it. |
| `A hub with 4 ports` | Keyboards can hang on it. `1-2.1` is port 1 of the hub in port `1-2`. A USB 3 hub shows twice: once like this, and once as `No keyboard`. |
| `No keyboard` | Something else, such as the stick. |
| `May be a keyboard` | It does not offer the simple form of data that minos reads. |
| `Failed` | The row below names the step and the reason. |
| `Not reached in time` | minos had no time left for it. |

## See a crash

```
cargo run crash-test
```

This builds another image, `image/minos-crash-test.img`, and starts it. It is the same minos with
one more command, `crash`, which breaks minos on purpose. The screen then says what went wrong:

| Type | What happens |
|---|---|
| `crash` | Nothing breaks. It lists the three choices. |
| `crash code` | minos's own code fails. The screen names the source file and the line. |
| `crash memory` | minos uses memory it must not touch. The screen names the address. |
| `crash stack` | minos runs out of stack, where a program keeps track of unfinished work. |

After a crash minos does nothing more, not even `shutdown`. Go back to Terminal and press Control and
C together to end the emulator. Then start again to try the next one.

## Put it on a USB stick

These steps have worked on one laptop, a Lenovo Legion Pro 5.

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

   For the USB test copy, write `image/minos-usb-test.img` instead.

   It asks for your Mac's password, shows nothing while you type it, and is silent until it is done.
   The Mac may then say that it cannot read the disk. That is expected; choose Eject. If it says
   nothing, eject the stick yourself before you pull it out: `diskutil eject /dev/diskN`.

   All went well if the last line begins with `42991616 bytes transferred`, the size of the image.
3. **On a Windows laptop, first have your BitLocker recovery key ready.** Windows may ask for it
   after the next step. You find it at [aka.ms/myrecoverykey](https://aka.ms/myrecoverykey).
4. Turn **Secure Boot** off in the laptop's firmware settings, since minos is not signed. You reach
   them with a key pressed right after switching on, often F2, F10 or Delete.
5. Start the laptop from the stick. The key for choosing it is often F12, F9 or Esc.
6. When you are done, type `shutdown`, take the stick out and **turn Secure Boot back on**.

If a keyboard does not type, "Type on a USB keyboard" says which ones work and what to do. The next
section says how to get out.

## When something fails

**In Terminal**

| What you see | What to do |
|---|---|
| `command not found: cargo` | Open a new Terminal window. If it stays, install Rust. |
| `command not found: brew` | Run the commands Homebrew's installer showed under `Next steps`, or install Homebrew. Then open a new Terminal window. |
| ``could not find `Cargo.toml` `` | Terminal is in another folder. Go to the folder `minos`, as in "Build it". |
| `target may not be installed` | Run the `rustup target add` line from "Install the tools". |
| ``failed to get `uefi-raw` as a dependency`` | The first build needs the internet. Connect, then build again. |
| `is not supported by the following package` | Rust is older than 1.100. Run `rustup update`. |
| `There is no image yet. Build it first: cargo run build` | Do that, then start again. |
| `The emulator is not installed. Install it with: brew install qemu` | Do that, then start again. |
| `Failed to get "write" lock` | minos is already running. Type `shutdown` in its window first. |
| A line that begins with `dd:`, or fewer bytes than in "Put it on a USB stick" | The stick is not written whole. Find its number again, then run both commands of step 2 again: the first makes the Mac let go of the stick. |

If the emulator no longer reacts, press Control and C together in Terminal. That ends it.

**On minos's screen**

| What you see | What to do |
|---|---|
| `There is no command called "hello".` | Type `help` to see every command. |
| `date takes no extra words.` | Type the command on its own. |
| `minos cannot start.` and a kernel file that is missing, cut short or damaged | Build the image again. If you use a stick, write it again too. |
| `minos cannot start.` and another reason | Do what the last line on the screen says. |
| A message about a USB keyboard, device or controller | See the table in "Type on a USB keyboard". |
| `minos has crashed.` | Switch the PC off and on again. In the emulator, press Control and C in Terminal. |

**On a laptop.** Most of this is advice, not experience.

| What you see | What to do |
|---|---|
| Windows starts, or the laptop refuses the stick | Check that Secure Boot is off. Choose the stick again with the start key. If that does not help, write the stick again. |
| Windows asks for a BitLocker key | Type the recovery key from step 3. |
| The keyboard does nothing | Do what the message above the prompt says. If there is none, start the USB test copy, as in "See what minos finds on USB". Switch off as in the next row. |
| `shutdown` or `reboot` does nothing | Hold the power button until the laptop switches off. |

However you stop, take the stick out and turn Secure Boot back on. The laptop then starts as before.

## How it is put together

| Folder | What is in it |
|---|---|
| `bootloader` | The program the PC's firmware starts. It loads the kernel. |
| `kernel` | minos itself: the drivers, the prompt and the commands. |
| `shared` | What both need, and everything that touches no hardware. |
| `build-tool` | Runs on the Mac: builds the image and starts the emulator. |
| `proof` | The checks, and the program that records the moving picture above. |
| `pictures` | That moving picture. |

A good place to start reading is [`kernel/src/main.rs`](kernel/src/main.rs).

## Check it

```
python3 proof/verify.py
```

This builds minos in a fresh folder, starts it in emulators without a window, types on their
keyboards and reads their screens. `python3 proof/verify.py --list` names every check.

Some checks measure time and need a quiet Mac, so close other programs first. On a busy Mac, those
whose names end in `key-timing` or `startup-time`, five in all, wait for up to ten minutes, then say
`NOT MEASURED`, which does not count as passed. `clock-crosses-midnight` and `clock-keeps-time` do
not wait, and can fail there.

The moving picture at the top is made by a program too. After a change to minos, make it again:

```
python3 proof/record.py
```

This builds minos in a fresh folder, starts it in an emulator without a window, types the commands
and writes `pictures/minos.gif`.

## Licence

minos is under the [MIT licence](LICENSE).
