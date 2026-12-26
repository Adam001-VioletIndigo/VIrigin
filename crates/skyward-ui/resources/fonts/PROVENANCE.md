# vivo Sans, as it came

`vivoSans-Bold.ttf` is vivo Sans Bold, taken from the phone's own firmware and
put here unchanged. Not a byte of it is edited: no subsetting, no renaming, no
re-encoding. The SHA-256 below is of the file as vivo shipped it.

    a99f240e2e6c1a91db81b10b94e54bd79372c8bdb39013dbb9edb3312e856456  vivoSans-Bold.ttf

`vivoSans-License.txt` is vivo's own agreement for the typeface, also unchanged
(SHA-256 `0f31f382d760f6c285f33bf54cf10b3e123bd0374e4ed0c8401421291fe9ebd3`).
It is the terms this repository distributes the font under, and it is not the
GPL or the AGPL: the font stays vivo's, licensed to whoever uses Skyward under
vivo's terms.

The typeface is © vivo Mobile Communication Co., Ltd. (维沃移动通信有限公司).
This repository is not affiliated with vivo, and nothing here grants a right to
the typeface beyond what that agreement gives.

The build reads the two files from this folder by default, so an image can be
packed from a clone without hunting for a font first:

```sh
--font crates/skyward-ui/resources/fonts/vivoSans-Bold.ttf \
--font-license crates/skyward-ui/resources/fonts/vivoSans-License.txt \
--mono crates/skyward-ui/resources/fonts/vivoSans-Bold.ttf \
--mono-license crates/skyward-ui/resources/fonts/vivoSans-License.txt
```

The recovery shows the agreement on its own Font page, read from the file the
packer embedded, so what a user can read on the phone is this same text.
