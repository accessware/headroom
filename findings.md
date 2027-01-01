# Direct USB battery protocol

Headroom queries the base station or dongle over Windows HID. It does not need SteelSeries GG, Engine, a local HTTP API, or a custom USB driver.

Each supported headset family is a profile in `src/battery.rs`: its product ids, USB interface, report size, query header, and decoder. The sections below describe the Nova Pro Wireless; [the Nova 7X](#arctis-nova-7x), which the Nova 7 shares, and [7X Gen 2](#arctis-nova-7x-gen-2), [the Nova Elite](#arctis-nova-elite) and [Nova Pro Omni](#arctis-nova-pro-omni), and [the Nova 5](#arctis-nova-5) follow them.

## Find the status interface

Enumerate present HID device interfaces with SetupAPI. Filter device paths for vendor `1038`, product `12e0` (Nova Pro Wireless) or `12e5` (Wireless X), USB interface `04`.

Confirm the vendor/product with `HidD_GetAttributes`, then inspect HID capabilities. Use the collection with usage page `0xffc0`, usage `1`, and 64-byte input/output reports. Do not use the separate `0xff00` notification collection.

Open the status interface with shared read/write access and overlapped I/O. The implementation rediscovers and opens it on each poll, so a disconnected or reconnected station does not leave a stale persistent handle.

## Query and decode

Write this 64-byte output report:

```text
06 B0 00 00 ... (remaining bytes zero)
```

This is a status query. No save, reset, configuration, or firmware commands are sent.

Read input reports until a matching `06 B0` header arrives, with an overall 1.5-second read deadline. Require at least 16 bytes before decoding:

| Zero-based byte offset | Meaning |
| --- | --- |
| 0 | Report id `06` |
| 1 | Status command `B0` |
| 6 | Headset battery step, 0–8 |
| 7 | Dock/spare battery step, 0–8 |
| 15 | Headset connection/charging state |

Known headset states:

| Value | Display |
| --- | --- |
| `01` | Off or out of range; do not display the cached headset level |
| `02` | Charging |
| `08` | On battery |

Other state values are displayed as unavailable with their raw code; they are not assumed to mean connected. Battery codes outside 0–8, truncated frames, and unrelated reports are rejected.

Percentages are integer `step * 100 / 8`, giving 0, 12, 25, 37, 50, 62, 75, 87, and 100. Intermediate readings are labeled “About” because this is a coarse battery gauge, not a continuous measurement.

The dock state follows the convention used by GG: zero is treated as no battery, steps 1–7 as charging, and step 8 as charged. This state is inferred from the dock's level; the headset state byte must not be applied to the spare. A very low spare may be indistinguishable from an absent battery.

Both reads and writes use timed overlapped I/O. A pending operation is cancelled and its completion awaited before releasing its buffer or event handle. Device and event handles, preparsed capability data, and the SetupAPI enumeration set are released on every exit path.

## Local verification

Verified on 2026-11-06 with the `1038:12e0` base station:

```text
06 b0 00 00 01 00 03 08 08 01 02 0a 05 00 08 08 ...
```

The remaining bytes were zero. The independent Python probe and Rust reader both decoded headset step 3 (about 37%), spare step 8 (100%), and headset state `08` (on battery).

After the user quit GG, process enumeration found neither GG nor Engine running. The Rust hardware test returned the same readings with both processes absent. Native window inspection also verified the two-line display and both Close and Escape behavior. No audio or device settings were changed.

Intermediate dock levels, removal/reinsertion, headset-off behavior, and the X variant have parser coverage or protocol references, but were not physically exercised during this session. They remain useful hardware checks for future contributors.

## Arctis Nova 7X

Vendor `1038`, product `2206`, USB interface `03`, usage page `0xffc0`, usage `1`. Reports are 65 bytes as Windows sees them: a report id of `00` (the device doesn't use ids) followed by a 64-byte payload.

Write `00 B0 00 ...` (65 bytes) and read until a report starting `00 B0` arrives, with the same 1.5-second deadline as above. Offsets are zero-based in the 65-byte report:

| Offset | Meaning |
| --- | --- |
| 0 | Report id `00` |
| 1 | Status command `B0` |
| 3 | Headset battery level, 0–4 (0, 25, 50, 75, 100%) |
| 4 | Headset state |

Known states: `00` offline (the level isn't shown or validated), `01` and `02` charging, `03` on battery. Anything else is displayed as unavailable with its raw code. There is no spare battery.

Verified on 2026-11-22 with a `1038:2206` dongle. The reply was `00 b0 03 03 03 64 64 00 00 00 2e 30 30 ...`. The headset was at 75% and not charging, as GG showed, so level `03` is 75% on this scale. Bytes 5 and 6 (`64 64`) are not decoded. The rest of the reply looks like an ASCII firmware version. Charging, offline, and other charge levels have parser coverage only.

The Nova 7 (`1038:2202`) works the same way. Its owner verified it on Windows 11 with GG closed for the query ([issue 20](https://github.com/accessware/headroom/issues/20)): on `MI_03`, usage page `0xffc0`, with 65-byte reports, the reply was `00 b0 03 04 03 64 13 02 00 01 ...`, decoded as 100% on battery, which GG also showed. Byte 6 changed between queries (`13`, then `08`), which fits the chatmix. HeadsetControl lists this id with the same discrete scale. Charging, offline and lower levels weren't exercised on a Nova 7.

HeadsetControl lists other Nova 7 and 7X product ids (`22a4` with the same discrete scale, `22a5`, `2258`, `229e`, `22ad` and others with a direct 0–100 percentage). Headroom recognizes `2202` and `2206`, and `229e` as described below, until the others are verified on hardware.

### Arctis Nova 7X Gen 2

Vendor `1038`, product `229e`. The query, interface and offsets are the Nova 7X's, but byte 3 is the headset battery as an exact percentage, 0–100, rather than a 0–4 step. Byte 4 has the Nova 7X's state codes. An offline headset's level isn't shown or validated. Otherwise levels above 100 are rejected.

Verified on 2026-12-11 with a `1038:229e` dongle, which Windows names "Arctis Nova 7X Gen 2", with GG and Engine not running. SetupAPI and `HidP_GetCaps` enumerated these collections:

| USB interface | Usage page | Usage | Input bytes | Output bytes |
| --- | --- | --- | ---: | ---: |
| `MI_03` | `FFC0` | `0001` | 65 | 65 |
| `MI_04` | `000C` | `0001` | 5 | 0 |
| `MI_05` | `FF00` | `0001` | 65 | 65 |

Only `MI_03` was queried. Three queries returned `00 b0 03 35 03 4c 64 00 ...`, decoded as 53% on battery. HeadsetControl, which counts from after the report id, reads the percentage from the same byte, and treats bytes 5 and 6 (`4c 64`) as the chatmix's game and chat volumes; they aren't decoded. Byte 2 isn't decoded. Charging, offline, and other levels have parser coverage only.

## Arctis Nova Elite

Vendor `1038`, product `2244` (`2270` for the Sage & Gold edition, untested), USB interface `03`. That interface has two vendor collections. `col01` has usage page `0xffc0`, usage `1` and 64-byte input/output reports, and carries the status query and its reply. `col02` (usage page `0xff00`) carries the base station's own event reports, and isn't used. Both collections match the profile's device path, and the capability check selects `col01`.

Write `01 B0 00 ...` (64 bytes) on `col01`, and read until a report starting `01 B0` arrives, with the same 1.5-second deadline as above. The layout is the Nova Pro's, but the levels are exact percentages:

| Offset | Meaning |
| --- | --- |
| 0 | Report id `01` |
| 1 | Status command `B0` |
| 6 | Headset battery, 0–100% |
| 7 | Spare battery in the base station's charger, 0–100% |
| 15 | Headset state, with the Nova Pro's codes |

Levels above 100 are rejected. The spare is treated as on the Nova Pro: 0 means no battery, 100 means charged, and anything between means charging.

Verified on 2026-11-24 with a `1038:2244` base station. Its `col01` capabilities were read live, and the Rust hardware test returned headset 57% on battery and spare 100% charged. Replies captured by the earlier steelcage project include:

```text
01 b0 00 00 01 00 59 64 08 00 00 0a 00 00 08 08 03   headset 89%, on battery; spare 100%
01 b0 00 00 01 00 64 57 08 00 00 0a 00 00 08 08 03   headset 100%, on battery; spare 87%
01 b0 00 00 01 00 00 64 08 00 00 0a 00 00 04 01 03   headset off (level reads 0); spare 100%
```

States `08` (on battery) and `01` (off) were observed. `02` (charging) is assumed from the Nova Pro, but hasn't been seen on an Elite. Bytes 14 and 16 aren't decoded.

### Arctis Nova Pro Omni

Vendor `1038`, product `2290`. Despite the name, it follows the Nova Elite's protocol rather than the Nova Pro Wireless's: the same interface, collections, query, offsets and exact percentages, so it shares the Elite's profile.

Verified on 2026-12-31 with a `1038:2290` base station, with GG and Engine not running. `HidP_GetCaps` reported these collections:

| Collection | Usage page | Usage | Input bytes | Output bytes |
| --- | --- | --- | ---: | ---: |
| `MI_03`, `col01` | `FFC0` | `0001` | 64 | 64 |
| `MI_03`, `col02` | `FF00` | `0001` | 64 | 64 |
| `MI_04` | `000C` | `0001` | 2 | 0 |

Only `col01` was queried. The rest of each reply was zero:

```text
01 b0 00 00 01 00 5b 64 0a 01 01 00 05 00 08 08 03   headset 91%, on battery; spare 100%
01 b0 00 00 01 00 5a 64 0a 01 01 00 05 00 08 02 03   headset 90%, on, charging by cable; spare 100%
01 b0 00 00 01 00 5b 00 0a 01 01 00 05 00 08 02 03   headset 91%, on, charging by cable; spare removed
01 b0 00 00 01 00 00 64 0a 01 01 00 05 00 04 01 03   headset off (level reads 0); spare 100%
```

HeadsetControl reads the headset's level and state from the same bytes, but doesn't read the spare. All three of the Nova Pro's states were observed: `08` (on battery), `02` (charging) and `01` (off). Removing the spare made its level 0, which confirms that 0 means an empty slot. A spare that's still charging wasn't exercised on an Omni.

## Arctis Nova 5

Vendor `1038`, product `2232` (`2253` for the Nova 5X), USB interface `03`, usage page `0xffc0`, usage `1`. As on the Nova 7X, reports are 65 bytes with a report id of `00`. Interface `05` has a second vendor collection (usage page `0xff00`), which isn't used.

Write `00 B0 00 ...` (65 bytes) and read until a report starting `00 B0` arrives, with the same 1.5-second deadline as above. Offsets are zero-based in the 65-byte report, one more than in HeadsetControl and the Linux driver, which count from after the report id:

| Offset | Meaning |
| --- | --- |
| 0 | Report id `00` |
| 1 | Status command `B0` |
| 2 | Connection: `02` offline, `03` connected |
| 4 | Headset battery, 0–100% |
| 5 | Charge state: `01` charging, `03` on battery |

An offline headset's level isn't shown or validated. Otherwise levels above 100 are rejected, and connection or charge codes other than those listed are displayed as unavailable with their raw code. Byte 3 isn't decoded. There is no spare battery.

Verified on 2026-11-27 with a `1038:2232` base station. The collection's capabilities were read live (65-byte input and output reports), and the reply was `00 b0 03 03 2f 03 00 ...`, decoded as 47% on battery. On the Nova 5, charging and offline have parser coverage only. They come from HeadsetControl and the Linux driver, which both treat connection `02` as offline and charge state `01` as charging.

Verified on 2026-11-24 with a `1038:2253` Nova 5X dongle, with GG and Engine stopped. SetupAPI and `HidP_GetCaps` enumerated these collections:

| USB interface | Usage page | Usage | Input bytes | Output bytes |
| --- | --- | --- | ---: | ---: |
| `MI_03` | `FFC0` | `0001` | 65 | 65 |
| `MI_04` | `000C` | `0001` | 5 | 0 |
| `MI_05` | `FF00` | `0001` | 65 | 65 |

Only `MI_03` was queried. The rest of each reply was zero:

| Hardware state | Reply prefix | Reading |
| --- | --- | --- |
| On, USB charging cable attached | `00 B0 03 02 42 01 64` | 66%, charging |
| On, after unplugging the cable | `00 B0 03 02 44 03 64` | 68%, on battery |
| On, later sample | `00 B0 03 02 4B 03 64` | 75%, on battery |
| Off, dongle still connected | `00 B0 02 02 0C 03 64` | Off or out of range |

HeadsetControl 4.3.0 agreed with both on-battery readings on the same machine, and reported the off headset as `BATTERY_UNAVAILABLE`. The off reply kept the last level (12%) and charge code, which confirms that an offline level is stale. An [external capture](https://github.com/CachyOS/distribution/issues/628), `B0 03 03 61 03 64 64 00` without the report id, follows the same layout.

The Xbox edition of the Nova Pro Wireless (`1038:225e`) isn't a HID device on Windows. It's driven by the Xbox controller driver (`dc1-controller`) with generic USB audio, and has no HID interfaces to query.

## References

- [HeadsetControl device protocol](https://github.com/Sapd/HeadsetControl/blob/master/lib/devices/steelseries_arctis_nova_pro_wireless.hpp): product ids, interface number, status request, headset battery scale and state codes.
- [HeadsetControl Nova Pro Omni protocol](https://github.com/Sapd/HeadsetControl/blob/master/lib/devices/steelseries_arctis_nova_pro_omni.hpp): the product id, collection, status request, headset battery byte and state codes.
- [HeadsetControl Nova 7 protocol](https://github.com/Sapd/HeadsetControl/blob/master/lib/devices/steelseries_arctis_nova_7.hpp): the Nova 7 and 7X product ids, interface number, status request, and battery scales.
- [HeadsetControl Nova 5 protocol](https://github.com/Sapd/HeadsetControl/blob/master/lib/devices/steelseries_arctis_nova_5.hpp): the Nova 5 and 5X product ids, interface number, status request, battery byte and state codes.
- [Linux SteelSeries Arctis HID driver patch](https://lkml.iu.edu/2602.3/08370.html): an independent Nova 5 status parser with the same offsets and codes.
- [HeadsetBatteryTray protocol notes](https://github.com/Teknesyum/HeadsetBatteryTray#how-it-works): Windows collection selection and report format.
- [Rigstats control architecture notes](https://github.com/dvalfrid/rigstats/blob/main/docs/control-architecture.md): spare battery byte and scale, marked unverified there.

These projects were consulted for protocol facts. This repository contains an independently written Windows transport and parser; it does not bundle their implementations. The initial GG HTTP approach has been removed from the app.
