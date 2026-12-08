# Records the README screenshots from the demo example. Run it with `just screenshots`.

Set Shell zsh
Set FontFamily "Menlo"
Set FontSize 14
Set Width 1400
Set Height 820
Set Padding 16
Set Theme "Catppuccin Mocha"
Set TypingSpeed 80ms

Hide
Type "clear && target/debug/examples/demo"
Enter
Sleep 2s
Show

Sleep 1s
Screenshot assets/screenshots/dashboard.png

Tab
Sleep 1s
Screenshot assets/screenshots/detail.png
Escape
Sleep 500ms

Type "/"
Sleep 300ms
Type "acme"
Sleep 1s
Screenshot assets/screenshots/search.png
Escape
Sleep 500ms

Type "v"
Sleep 1s
Screenshot assets/screenshots/project-view.png

Type "q"
Sleep 500ms
