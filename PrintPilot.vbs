Set WshShell = CreateObject("WScript.Shell")
Set fso = CreateObject("Scripting.FileSystemObject")
strDir = fso.GetParentFolderName(WScript.ScriptFullName)
WshShell.CurrentDirectory = strDir

strPython = strDir & "\.venv\Scripts\python.exe"
If Not fso.FileExists(strPython) Then
    WshShell.Run "cmd /c """ & strDir & "\run.bat""", 1, True
Else
    strCmd = """" & strPython & """ -m print_pilot"
    WshShell.Environment("PROCESS")("PYTHONPATH") = strDir & "\src"
    WshShell.Run strCmd, 0, False
End If
