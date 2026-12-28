<p align="center"><img src="docs/img/icon.png" width="96" alt=""></p>
<h1 align="center">betterWTU</h1>
<p align="center"><b>Turn on your Nikon and your photos and videos copy themselves to your Windows PC, sorted into folders.</b><br>Automatic, over Wi-Fi or a USB cable. Written in Rust.</p>
<p align="center"><a href="../../releases/latest"><b>Download for Windows</b></a> · <b>English</b> · <a href="README.es.md">Español</a></p>

I made this app because I needed Nikon's Wireless Transmitter Utility (WTU), but one that worked well with my cameras. It is a small icon next to the clock that waits for the camera and copies what's new.

**You won't notice it running.** This is Windows Task Manager with betterWTU waiting in the background: 0% CPU, 2.8 MB of memory, no disk and no network.

<p align="center"><img src="docs/img/idle.png" alt="Task Manager: betterWTU, 0% CPU, 2.8 MB of memory, 0 MB/s disk, 0 Mbps network, 0% GPU"></p>

> **Used and tested with a Nikon ZR and a Nikon Z5. No other camera has been tried yet.** Others may work, but nobody has checked. If you try one, [tell me how it went](../../issues/new/choose), good or bad.

## How it works

### Over Wi-Fi

You only pair the camera the first time. The Z5 works a little differently: on mine, you also have to switch on the camera's Wi-Fi each time you turn it on ([see here](#z5-over-wi-fi)). With the cable you don't.

<table>
<tr>
<th width="33%">1. Pair it, once</th>
<th width="33%">2. Turn on the camera</th>
<th width="33%">3. That's it</th>
</tr>
<tr>
<td valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/img/pair-en-dark.png"><img alt="betterWTU asks whether the camera shows the number 1652" src="docs/img/pair-en-light.png"></picture></td>
<td valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/img/copy-en-dark.png"><img alt="Copying 3 of 12, 22 seconds left" src="docs/img/copy-en-light.png"></picture></td>
<td valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/img/done-en-dark.png"><img alt="All caught up, 24 photos and 3 videos today" src="docs/img/done-en-light.png"></picture></td>
</tr>
<tr>
<td valign="top">Check that the number matches the one on the camera. You only do this once.</td>
<td valign="top">It connects by itself and copies what's new. You don't have to open anything.</td>
<td valign="top">Keep shooting: new photos arrive on their own.</td>
</tr>
</table>

### With the cable: plug it in, and it also does everything by itself

**Plug in the camera and turn it on.** With betterWTU open, that is all:

1. It notices the camera by itself.
2. It imports the new photos and videos.
3. It puts each one in its folder.

There is no pairing, no import button and no folder to choose each time. The first time you connect a camera, it asks whether you want everything on the card or only what you shoot from then on.

Your files end up like this, sorted by day or by camera:

```
Pictures\Nikon\
└─ 2026-12-27\
   ├─ ZR\
   │  ├─ Photos\   DSC_0353.NEF
   │  └─ Video\    DSC_0361.MP4
   └─ Z5\
      └─ Photos\   DSC_1549.NEF
```

### What it copies by itself

| | |
|---|---|
| **Photos** | ✅ Automatic, to the `Photos` folder |
| **Regular videos** | ✅ Automatic, to the `Video` folder |
| **RAW videos** (R3D, N-RAW, ProRes RAW) | ✅ The light proxy, automatic.<br>✋ The original, only when you ask for it, because it can take tens of GB |

**Only the RAW originals are imported by hand.** If you want them automatic too, open that camera in betterWTU and set **RAW videos** to **Both**.

The Z5 over Wi-Fi is the exception: there, [the camera decides what to send](#z5-over-wi-fi).

<table>
<tr>
<td valign="top" width="50%"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/img/raw-en-dark.png"><img alt="List titled RAW videos: R3D clips, each with an Import button" src="docs/img/raw-en-light.png"></picture></td>
<td valign="top" width="50%"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/img/camera-en-dark.png"><img alt="Page of a camera, with the option RAW videos: Proxy only or Both" src="docs/img/camera-en-light.png"></picture></td>
</tr>
<tr>
<td valign="top"><b>By hand:</b> this list only shows RAW videos. Pick the ones you want.</td>
<td valign="top"><b>Automatic:</b> with <b>Both</b>, the originals from that camera are always copied.</td>
</tr>
</table>

## What's good about it

- **It works by itself, over Wi-Fi or by cable.** It can start with Windows, and it connects every time the camera comes back.
- **Videos too.** From a camera that opens its card, such as the ZR, videos are copied without marking them one by one.
- **Several cameras at once.** I have copied from the ZR and the Z5 at the same time.
- **Photos go first.** Take a photo while a long video is copying, and the photo jumps the queue.
- **If it gets cut off, it carries on.** Lost Wi-Fi, camera turned off, PC closed: it picks up where it left off.
- **It lets you record.** You can film while connected. On the ZR, copying waits until you stop.
- **RAW video without filling your disk.** You get the light proxies right away, and decide what to do with the big originals.
- **No duplicates.** With the same photo on both cards, it copies it once. It also remembers what it already copied.
- **It looks after your files.** betterWTU never deletes or writes anything on the card, and never overwrites a file on your PC.
- **It can check a whole card before you format it.** *Check card* reads the card again and compares it byte by byte with the copies on your PC. It tells you what is different and what is only on the card.
- **Small.** One file under 2 MB, with no browser inside.

## Does it work with my camera?

| Camera | Wi-Fi | USB cable |
|---|---|---|
| **Nikon ZR**, firmware 2.00 | ✅ Tested. Copies everything new on both cards | ✅ Tested with photos and proxies. It also lets you record |
| **Nikon Z5**, firmware 1.50 | ✅ Tested, but the camera decides what to send ([see below](#z5-over-wi-fi)) | ✅ Tested. Copies the whole card. It also lets you record |
| Z6, Z7, Z50 (first generation) | Not tested. Expected to behave like the Z5 | Not tested |
| Other Nikon Z | Not tested. Expected to behave like the ZR | Not tested |
| Nikon DSLRs | No | Not tested |

"Expected" is a guess based on how similar cameras talk, not a promise.

### Z5 over Wi-Fi

Over Wi-Fi, the Z5 does not let the PC read its card. It sends the photos itself, and betterWTU receives them.

- **New photos:** set **Connect to PC > Options > Auto send** to On.
- **Older photos and videos:** mark them on the camera, during playback.
- **The whole card:** use the cable.
- **Keep "Delete after send" off.** If it is on, the *camera* deletes each photo from the card once sent, and the only copy left is the one on your PC.
- **If it doesn't come back after closing betterWTU,** switch the camera's Wi-Fi off and on. My Z5 hasn't needed it so far, but a similar camera, the Z6, has.
- **On my Z5, Wi-Fi is off every time the camera is turned on.** I haven't found a way to change that.

## Install

You need 64-bit Windows 10 or 11. [Download one of the two](../../releases/latest); the app inside is the same:

- **`betterWTU-setup.exe`** installs it just for you, without administrator rights, and adds it to the Start menu. It can update itself: **Settings > Check for updates**.
- **`betterWTU-standalone.exe`** runs without installing. Good for trying it out. To update, download the new one.

**Windows may warn you.** The app is new and not signed. If you see "Windows protected your PC", it is because Windows doesn't know it yet. If your antivirus says it is a *virus*, don't turn the antivirus off: [send me the exact name it gives](../../issues/new/choose).

Then, to connect the camera:

- **By Wi-Fi:** on the camera, open *Connect to computer* (*Connect to PC* on the Z5), create a profile for the same network as your PC, and betterWTU will find it. Close WTU and NX Tether first: the camera talks to one program at a time.
- **By cable:** plug it in and turn it on. Nothing to set up.

## Good to know

- **It is young.** Before formatting a card, check it and open a few of your copies.
- **After each copy it checks the size,** and in photos and regular videos also the start of the file. To check every byte, use *Check card* on the camera's page (from version 0.5.0). It takes about as long as copying. For the Z5, use the cable.
- **If a copy is cut off, it carries on from a safe point:** the last part it had already made sure was on your disk.
- **Copying speed over Wi-Fi seems to depend mostly on the camera,** not on your router.
- **It only talks to your camera, on your own network.** No account, no cloud, no telemetry. It goes online only when you press **Check for updates**, to ask GitHub for the latest version. If you update, it checks the download against the size and SHA-256 published on GitHub, and does not install it if they don't match.
- Settings and the list of copied files are in `%LOCALAPPDATA%\betterWTU`. `ajustes.json` and `copiados.jsonl` contain your camera's serial number, so don't publish them. The report, `informe.txt`, doesn't.

## Help

- **Tried another camera?** [Open a camera report](../../issues/new/choose). It is the most useful thing you can do.
- **Want to build it or change the code?** See [CONTRIBUTING.md](CONTRIBUTING.md).
- **Curious about how the cameras talk?** See [docs/PROTOCOL.md](docs/PROTOCOL.md).

## An oddity

betterWTU also copies photos and videos over USB from a Panasonic Lumix DMC-FX3 and a Nokia 6500 classic. It's there because I use them. If you don't have either, ignore this: it changes nothing for you, and other USB drives are left alone.

If you do, choose **PC** on the Lumix or **Data storage** on the Nokia when you plug it in.

## Credits

These projects documented how Nikon cameras talk, and made this one possible: [OpenTether](https://github.com/nugamus/open-tether), [OpenZCine](https://github.com/erik-sutton95/OpenZCine), [OpenCine](https://github.com/erik-sutton95/OpenCine) and [libgphoto2](https://github.com/gphoto/libgphoto2).

Copyright (C) 2026 reallynormalchillguy. [GPL-3.0-or-later](LICENSE): if you share a modified version, share its code too, under the same license. Versions 0.4.0 and 0.5.0 came out under the MIT license. The components inside the app have [their own licenses](THIRD_PARTY_LICENSES.txt).

*Unofficial. Not made, endorsed or supported by Nikon. Nikon and the camera names are trademarks of their owner.*
