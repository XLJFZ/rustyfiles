# Windows scRGB preview experiment

This developer tool opens one photo in a standalone window and submits signed linear scRGB to a D3D11 FP16 swap chain. It is built and run by hand. The Rust workspace, application settings and release packaging are unaffected.

Use Windows 11 with Advanced Color (automatic color management) enabled on the test display. Install the Visual Studio C++ desktop workload and Windows SDK. From a Visual Studio x64 Native Tools Command Prompt at the repository root, run:

```bat
tools\scrgb-preview\build.cmd
tools\scrgb-preview\out\scRGB-preview.exe --test
tools\scrgb-preview\out\scRGB-preview.exe path\to\photo.jpg
tools\scrgb-preview\out\scRGB-preview.exe --verify path\to\photo.jpg
tools\scrgb-preview\out\scRGB-preview.exe --verify-rotations path\to\photo.jpg
```

Choose an opaque RGB photo that Windows Imaging Component (WIC) can decode. The embedded ICC profile must match either the Display P3 profile with SHA-256 `7e1c7ec53e8ea35fed3e169dee62115ac045f26c7bc256fab16a5c26c29eacbd` or the Adobe RGB profile with SHA-256 `304f569a83c1e5eddaddac54e99ed03339333db013738bb499ab64f049887e28`. JPEG and TIFF are supported through WIC. HEIC requires the appropriate installed WIC codec and one of the supported embedded profiles. The input limit is 8192 pixels per side and 32 million pixels in total. Escape or Space closes the window.

Press Ctrl+R in the interactive window to turn the photo clockwise by 90 degrees. The window fits the rotated photo on the current display. Rotation applies after EXIF orientation and leaves the file unchanged.

`--test` checks saturated red, green and cyan, orientation, rotation and a 16-bit dark ramp using generated pixels. `--verify` reads the FP16 swap buffer back, compares it with the CPU output, prints the result after `Present` succeeds and closes the window. `--verify-rotations` checks the initial frame and four clockwise turns on the same swap chain. Expect five lines at 0, 90, 180, 270 and 0 degrees with `mismatched_rows=0`. A successful readback establishes the data sent to DXGI. Monitor output and ICC accuracy require a separate display test. To compare two monitors, leave automatic color management enabled, open the same photo on each display and repeat with the window moved between them.

The experiment uses fixed transfer functions and matrices for the two matched profiles. It does not interpret arbitrary ICC profiles or HDR transfer functions. Transparency is not supported. Windows handles display conversion from the tagged swap chain, so the tool does not apply an additional display ICC transform.
