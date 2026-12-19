# ConPTY

`conpty.dll` and `OpenConsole.exe` are the x64 files from the NuGet package
[Microsoft.Windows.Console.ConPTY](https://www.nuget.org/packages/Microsoft.Windows.Console.ConPTY)
1.25.261109001, published by Microsoft under the MIT license (see [LICENSE](LICENSE), from
[microsoft/terminal](https://github.com/microsoft/terminal)). The package SHA-512 is
`c00e856da8b699496c17627ea66b561284531e2022b081a86c5c49f6ee2bf57144ba0f499ce9f4cee70f2c86ff7b3f77266e09517afca63f9702cc16669ccb5e`.
Both files carry Microsoft Corporation Authenticode signatures.

| Package path | File |
| --- | --- |
| `runtimes/win-x64/native/conpty.dll` | `conpty.dll` |
| `build/native/runtimes/x64/OpenConsole.exe` | `OpenConsole.exe` |

`build.rs` copies both files to the profile directory, next to `n2n-terminal.exe`.
`alacritty_terminal` loads `conpty.dll` from the executable's directory or `PATH`, and `conpty.dll`
starts the `OpenConsole.exe` beside it. Test executables live elsewhere and find the copies through the
profile directory that Cargo adds to `PATH`.

The ConPTY built into Windows drops OSC sequences written to the console input, so programs never
receive OSC replies such as OSC 52 clipboard reads or OSC 10, 11 and 4 color reports. This version
passes them through.

To update, download a newer package, compare its SHA-512 with the value NuGet publishes, replace both
files and this note, and run the OSC 52 checks in the window test.
