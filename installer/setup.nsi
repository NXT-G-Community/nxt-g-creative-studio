; The file people download. It has no pages of its own: it unpacks the program and its package to a temporary
; folder and starts the program with --setup. The program draws the setup window and does the work.
;
; makensis -DVERSION=2.0.0 -DSOURCE=<folder with program, loader and package> -DOUT=<setup.exe> -DICON=<icon.ico> setup.nsi
Unicode true
SilentInstall silent
RequestExecutionLevel user
ManifestDPIAware true
ManifestSupportedOS all
CRCCheck on
Name "NXT-G Creative Studio"
OutFile "${OUT}"
Icon "${ICON}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "NXT-G Creative Studio"
VIAddVersionKey "FileDescription" "NXT-G Creative Studio Setup"
VIAddVersionKey "CompanyName" "NXT-G"
VIAddVersionKey "LegalCopyright" "Copyright 2026 the NXT-G Creative Studio authors. Mozilla Public License 2.0"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

!include FileFunc.nsh
!include x64.nsh

Var Quiet

; Only somebody who starts it with /S wants silence. The script itself is always silent, and a MessageBox with /SD
; would then never be seen.
!macro Say TEXT
  ${If} $Quiet == 0
    MessageBox MB_OK|MB_ICONSTOP "${TEXT}"
  ${EndIf}
!macroend

Section
  StrCpy $Quiet 1
  ${GetParameters} $1
  ClearErrors
  ${GetOptions} $1 "/S" $2
  ${If} ${Errors}
    StrCpy $Quiet 0
  ${EndIf}
  ClearErrors
  ${IfNot} ${RunningX64}
    !insertmacro Say "NXT-G Creative Studio needs a 64-bit version of Windows 10 or 11."
    SetErrorLevel 2
    Quit
  ${EndIf}
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  SetCompress auto
  File "${SOURCE}\nxt-g-studio.exe"
  File "${SOURCE}\WebView2Loader.dll"
  ; Compressed already.
  SetCompress off
  File "${SOURCE}\studio.nxp"
  IfErrors broken
  ; The temporary folder could not be deleted while it is the working folder of a program.
  SetOutPath "$TEMP"
  ClearErrors
  ExecWait '"$PLUGINSDIR\nxt-g-studio.exe" --setup "$PLUGINSDIR\studio.nxp" $1' $0
  IfErrors broken
  SetErrorLevel $0
  Quit
broken:
  !insertmacro Say "The setup could not be unpacked. There may be too little space on the drive of your temporary files, or a security program stopped it.$\r$\n$\r$\nDownload it again or try once more."
  SetErrorLevel 3
SectionEnd
