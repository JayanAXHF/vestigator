# Betamax tape for vestigator: create an exam from a preset, track a chapter, plan the day,
# log habits and questions, then look at the dashboard.
# Render with: betamax run demo.tape

Output demo.gif

Require vestigator

Set Shell "zsh"
Set FontSize 16
Set Width 1400
Set Height 820
Set Padding 20
Set TypingSpeed 60ms
Set WaitTimeout 5s

# A throwaway database so the demo never touches real progress.
Type "vestigator --db /tmp/vestigator-demo.db"
Enter
Sleep 2s

Type `:exam new jee "JEE 2027" 2027-01-22`
Enter
Sleep 2s

# Kinematics: lectures done, practice started, priority, then onto the revision ladder.
Type "jjj"
Sleep 500ms
Type "11"
Sleep 500ms
Type "2"
Sleep 500ms
Type "r"
Sleep 1.5s
Type "/"
Type "pri:a"
Enter
Sleep 2s
Type "c"
Sleep 1s

# Plan the day (Tab moves on from the syllabus, where 1–3 are the tracks).
Tab
Sleep 1s
Type ":task Kinematics DPP 3 ch:phy/kinematics est:1h at:9-10"
Enter
Sleep 1s
Type ":task Formula sheet repeat:weekdays"
Enter
Sleep 1.5s

# Habits and questions.
Type ":habit Sleep by 11"
Enter
Sleep 500ms
Type " "
Sleep 1s
Type "5"
Sleep 500ms
Type "]]]+++"
Sleep 1.5s

Type "1"
Sleep 3s
Type "?"
Sleep 3s
Type "qq"
