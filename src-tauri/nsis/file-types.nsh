; Zenith trafia do „Otwórz za pomocą” i „Aplikacji domyślnych”, ale domyślny odtwarzacz wybiera zawsze użytkownik
!macro ZenithFileType EXT PROGID ON
  !if ${ON} == 1
    WriteRegStr SHCTX "Software\Classes\.${EXT}\OpenWithProgids" "${PROGID}" ""
    WriteRegStr SHCTX "${MANUPRODUCTKEY}\Capabilities\FileAssociations" ".${EXT}" "${PROGID}"
    WriteRegStr SHCTX "Software\Classes\SystemFileAssociations\.${EXT}\shell\${BUNDLEID}" "" "$(zenithOpenIn)"
    WriteRegStr SHCTX "Software\Classes\SystemFileAssociations\.${EXT}\shell\${BUNDLEID}" "Icon" "$INSTDIR\${MAINBINARYNAME}.exe,0"
    ; bez Player polecenie znika z menu, gdy zaznaczono więcej niż 15 plików
    WriteRegStr SHCTX "Software\Classes\SystemFileAssociations\.${EXT}\shell\${BUNDLEID}" "MultiSelectModel" "Player"
    WriteRegStr SHCTX "Software\Classes\SystemFileAssociations\.${EXT}\shell\${BUNDLEID}\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
  !else
    DeleteRegValue SHCTX "Software\Classes\.${EXT}\OpenWithProgids" "${PROGID}"
    ; klucze rozszerzeń bywają współdzielone z innymi programami, więc znikają tylko zupełnie puste
    DeleteRegKey /ifempty /ifnovalues SHCTX "Software\Classes\.${EXT}\OpenWithProgids"
    DeleteRegKey /ifempty /ifnovalues SHCTX "Software\Classes\.${EXT}"
    DeleteRegKey SHCTX "Software\Classes\SystemFileAssociations\.${EXT}\shell\${BUNDLEID}"
    DeleteRegKey /ifempty /ifnovalues SHCTX "Software\Classes\SystemFileAssociations\.${EXT}\shell"
    DeleteRegKey /ifempty /ifnovalues SHCTX "Software\Classes\SystemFileAssociations\.${EXT}"
  !endif
!macroend

!macro ZenithProgId PROGID DESC ON
  !if ${ON} == 1
    WriteRegStr SHCTX "Software\Classes\${PROGID}" "" "${DESC}"
    WriteRegStr SHCTX "Software\Classes\${PROGID}\DefaultIcon" "" "$INSTDIR\${MAINBINARYNAME}.exe,0"
    WriteRegStr SHCTX "Software\Classes\${PROGID}\shell\open\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
  !else
    DeleteRegKey SHCTX "Software\Classes\${PROGID}"
  !endif
!macroend

!macro ZenithFileTypes ON
  !insertmacro ZenithProgId "${BUNDLEID}.audio" "$(zenithAudioFile)" ${ON}
  !insertmacro ZenithProgId "${BUNDLEID}.playlist" "$(zenithPlaylistFile)" ${ON}
  !insertmacro ZenithFileType mp3 "${BUNDLEID}.audio" ${ON}
  !insertmacro ZenithFileType flac "${BUNDLEID}.audio" ${ON}
  !insertmacro ZenithFileType m4a "${BUNDLEID}.audio" ${ON}
  !insertmacro ZenithFileType aac "${BUNDLEID}.audio" ${ON}
  !insertmacro ZenithFileType opus "${BUNDLEID}.audio" ${ON}
  !insertmacro ZenithFileType ogg "${BUNDLEID}.audio" ${ON}
  !insertmacro ZenithFileType wav "${BUNDLEID}.audio" ${ON}
  !insertmacro ZenithFileType m3u "${BUNDLEID}.playlist" ${ON}
  !insertmacro ZenithFileType m3u8 "${BUNDLEID}.playlist" ${ON}
  !if ${ON} == 1
    WriteRegStr SHCTX "${MANUPRODUCTKEY}\Capabilities" "ApplicationName" "${PRODUCTNAME}"
    WriteRegStr SHCTX "${MANUPRODUCTKEY}\Capabilities" "ApplicationDescription" "$(zenithAppDescription)"
    WriteRegStr SHCTX "Software\RegisteredApplications" "${BUNDLEID}" "${MANUPRODUCTKEY}\Capabilities"
  !else
    DeleteRegValue SHCTX "Software\RegisteredApplications" "${BUNDLEID}"
    DeleteRegKey SHCTX "${MANUPRODUCTKEY}\Capabilities"
  !endif
  ; SHCNE_ASSOCCHANGED, żeby Eksplorator od razu pokazał zmianę w menu i w „Otwórz za pomocą”
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; aktualizacja uruchamia stary deinstalator, a wybór z instalatora ma ją przetrwać
  ${If} $UpdateMode <> 1
    !insertmacro ZenithFileTypes 0
  ${EndIf}
!macroend
