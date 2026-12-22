; Closes Deskbud before Tauri's own check does. With "Hey buddy" on he's two processes, the buddy
; and his ears (deskbud.exe --ears), and Claude Code's hooks start a third for a moment. The stock
; check closes them all in one go through the restart manager, which fails when one ends with the
; other or is started again halfway: "Failed to kill Deskbud", with nothing left running.
; (Full paths: with Git installed, "find" can be another program.)
; So: end them by name until they stay gone. Never with their children (/T): what you opened
; through him (your browser) is one of those.
!ifndef BUDDY_EXE
  !define BUDDY_EXE "deskbud.exe"
!endif

!macro CloseBuddy ID
  Push $R8
  Push $R9
  nsExec::Exec '"$SYSDIR\cmd.exe" /c $SYSDIR\tasklist.exe /FI "IMAGENAME eq ${BUDDY_EXE}" | $SYSDIR\find.exe /I "${BUDDY_EXE}"'
  Pop $R9
  StrCmp $R9 "0" 0 buddy_gone_${ID}
  IfSilent buddy_close_${ID}
  StrCmp $PassiveMode "1" buddy_close_${ID}
  MessageBox MB_OKCANCEL|MB_ICONINFORMATION "Deskbud is running. Click OK to close him and go on." IDOK buddy_close_${ID}
  Pop $R9
  Pop $R8
  Abort
  buddy_close_${ID}:
  StrCpy $R8 0
  buddy_again_${ID}:
    nsExec::Exec '"$SYSDIR\taskkill.exe" /F /IM "${BUDDY_EXE}"'
    Pop $R9
    Sleep 500
    nsExec::Exec '"$SYSDIR\cmd.exe" /c $SYSDIR\tasklist.exe /FI "IMAGENAME eq ${BUDDY_EXE}" | $SYSDIR\find.exe /I "${BUDDY_EXE}"'
    Pop $R9
    StrCmp $R9 "0" 0 buddy_gone_${ID}
    IntOp $R8 $R8 + 1
    IntCmp $R8 10 buddy_gone_${ID} buddy_again_${ID} buddy_gone_${ID}
  buddy_gone_${ID}:
  Pop $R9
  Pop $R8
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro CloseBuddy "in"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro CloseBuddy "un"
!macroend
