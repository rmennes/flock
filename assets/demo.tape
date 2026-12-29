# Records the README animation: a session starts waiting and is picked out. Run it with
# `just animation`.

Output assets/demo.gif

Set Shell zsh
Set FontFamily "Menlo"
Set FontSize 15
Set Width 1300
Set Height 760
Set Padding 16
Set Theme "Catppuccin Mocha"

Hide
Type "clear && target/debug/examples/demo story"
Enter
Sleep 1s
Show

Sleep 6s
Type "n"
Sleep 4s
Tab
Sleep 4s
