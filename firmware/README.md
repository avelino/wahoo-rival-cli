# Official firmware

`RNNR_HW06_1.57.8.zip` is the last stable update package that Wahoo published for the ELEMNT RIVAL, hardware revision 6. It is an unmodified copy, kept here because the watch is discontinued and the download may go away.

It belongs to Wahoo and its suppliers. The license of this project does not cover it. If you own the rights and want it removed, open an issue.

Source: <http://bolt.wahoofitness.com/rnnr_hw06/1.57.8/RNNR_HW06_1.57.8.zip>

Check it before you use it:

```sh
cd firmware
shasum -a 256 -c SHA256SUMS
```

`watchface build` needs the `update` folder of this zip. See [docs/watch-faces.md](../docs/watch-faces.md).
