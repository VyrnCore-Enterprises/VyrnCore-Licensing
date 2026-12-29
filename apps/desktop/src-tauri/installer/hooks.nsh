; Steps added to the installation wizard. build-installer.ps1 fills in the thumbprint.

; The application stays in the notification area: end it before touching its files, so the
; wizard never has to give up with "cannot close the running processes".
!macro VYRNCORE_END_PROCESS
  nsExec::Exec '"$SYSDIR\taskkill.exe" /F /IM vyrncore-commerce-desktop.exe'
  Pop $0
  Sleep 800
!macroend

!macro NSIS_HOOK_PREINSTALL
  ; The installed version may be older and not know "--quit": end it directly.
  !insertmacro VYRNCORE_END_PROCESS
!macroend

; Trusting a certificate changes what Windows accepts, so it is asked, never assumed:
; the default answer is No, silent installations skip it, and Windows asks once more.
!macro NSIS_HOOK_POSTINSTALL
  IfSilent vyrncore_trust_done
  StrCmp $UpdateMode 1 vyrncore_trust_done
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "VyrnCore Commerce è firmato con un certificato creato da VyrnCore S.r.l.s.$\r$\n$\r$\nVuoi considerarlo attendibile per il tuo utente Windows? Da quel momento Windows accetterà come verificato ciò che è firmato con quel certificato.$\r$\n$\r$\nRispondi Sì solo se hai ricevuto questo programma direttamente da VyrnCore." IDNO vyrncore_trust_done
  nsExec::Exec '"$SYSDIR\certutil.exe" -user -addstore Root "$INSTDIR\vyrncore.cer"'
  nsExec::Exec '"$SYSDIR\certutil.exe" -user -addstore TrustedPublisher "$INSTDIR\vyrncore.cer"'
  vyrncore_trust_done:
!macroend

; An update keeps the choice already made.
!macro NSIS_HOOK_PREUNINSTALL
  ; First ask the application to close itself, which also ends its web view processes.
  IfFileExists "$INSTDIR\vyrncore-commerce-desktop.exe" 0 +4
    nsExec::Exec '"$INSTDIR\vyrncore-commerce-desktop.exe" --quit'
    Pop $0
    Sleep 1500
  !insertmacro VYRNCORE_END_PROCESS
  ${If} $UpdateMode <> 1
    nsExec::Exec '"$SYSDIR\certutil.exe" -user -delstore TrustedPublisher @THUMBPRINT@'
    nsExec::Exec '"$SYSDIR\certutil.exe" -user -delstore Root @THUMBPRINT@'
  ${EndIf}
!macroend
