# What we saw on real cameras

Notes from a Nikon ZR (firmware 2.00) and a Nikon Z5 (firmware 1.50), December 2026. The operation names come from [OpenTether](https://github.com/nugamus/open-tether), [OpenCine and OpenZCine](https://github.com/erik-sutton95) and libgphoto2. Other models and firmware versions may behave differently.

The cameras speak PTP/IP on TCP port 15740 and announce themselves with mDNS as `_ptp._tcp`.

## ZR over Wi-Fi

| What | Seen |
|---|---|
| Pairing | `0x952B` gives the code, `0x935A` with `0x2001` confirms it, and event `0x4008` means it was accepted. After that, the same GUID reconnects without a code |
| Recording while connected | Not allowed until `0x9435` with `1` (application mode) is sent |
| Is it recording? | Property `0xD0A4`, bit 10 |
| Which cards are in | `0x9209`. The standard `0x1004` can list cards that are not there |
| Files over 4 GB | `0x1008` reports `0xFFFFFFFF`. `0x9421` gives the real size and `0x9431` reads past 4 GB |
| New photo | Event `0x4002`, one per card. For a new video no event was seen, so the list has to be read again |
| Same photo on two cards | The dates can differ by one second |
| Reading as a recording starts | `0x101B` can answer `0x200F` for a moment. Try again |
| Losing the network while recording | The clip survived in both tests |
| Speed | 12 to 14 MB/s |

## Z5 over Wi-Fi

The Z5 lists its card (`0x9209` and `0x1007` work), but `0x1008` and `0x101B` answer `0x200F` for every file. Writing `1` to property `0xD1F0` does not change that. It only opens the files it is sending:

1. `0x9010` with `0x2001` gives the next file: one byte, `u32` handle, path, `u32` size and dates. That file can then be read with `0x1008` and `0x101B`.
2. **If nothing is queued, `0x9010` does not answer until something is.** On a Z6, OpenTether saw the camera refuse connections if it is cut off at that point, until its Wi-Fi is switched off and on. On the Z5 we cut it off once at that point, and it reconnected two seconds later.
3. The parameter seems to confirm the previous file, so betterWTU sends it only when that file is safely on disk. This matters if "Delete after send" is on.
4. Once a file has been read whole, the camera stops answering `0x1008` for it.

Files come oldest first. The low 14 bits of the handle are the photo number: `0x191945EA` is DSC_1514. The camera does not say how many files are left, so betterWTU works it out from the card list.

Recording works while connected over Wi-Fi, without writing `0xD1F0`. Speed: usually 2.2 to 3.6 MB/s, and 0.4 to 0.5 MB/s for three photos in a row, taken in another room, far from the router.

Sometimes `0x101B` answers `0x201F` (transaction cancelled) in the middle of a file. It did not recover within that session in any of the six times we saw it. Reconnecting and carrying on from the same point works: the camera offers the same file again through `0x9010`.

## ZR over USB

Works the same way as the Z5 over USB, with `0x9435` instead of `0xD1F0`: photos and proxies copied at 31 to 36 MB/s, and it records with the cable plugged in. Property `0xD10C` (USB speed) was `1`.

## Z5 over USB

The whole card can be read, at about 21 MB/s, through Windows Portable Devices and its `MTP_EXT` commands. No other driver is needed.

In video mode the camera did not record and kept disconnecting. After writing `1` to `0xD1F0` at the start of the session, it records normally.

## Never call

- `0x9521`: it blocks a Z6 in "Connect to PC" mode, according to OpenTether.
