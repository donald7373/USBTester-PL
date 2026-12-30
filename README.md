# USBTester PL 0.4.8 • Windows 11 x64

Niezależna modyfikacja [FlashTester 0.4.1](https://github.com/Dissimilis/FlashTester/tree/206380abd9e96346afa4cf42c850417ebde5fa1e), licencja MIT (zobacz LICENSE). Główne ekrany GUI i wykres benchmarku można przełączyć między PL i EN. Surowe komunikaty sterowników, część szczegółów diagnostycznych, CLI i eksport pozostają w formacie oryginalnym. [Dokumentacja oryginału](UPSTREAM.md) dotyczy wersji bazowej, w tym jej wydań i testów.

## Uruchomienie
Pobierz USBTester-PL-0.4.8-win64.exe z Releases. Jeden niepodpisany plik, bez instalatora. GUI wymaga OpenGL. Uruchom z dysku komputera. Przed testami skopiuj ważne pliki na inny dysk.

* Wybierz dysk fizyczny → **Kontroler i NAND**. VID/PID to wskazówka, nie dowód. Program szuka oznaczeń modeli w opisach urządzenia i pól `NAND:` lub `FLASHID=` z ciągłym ID. Jeśli ich nie ma, wklej 4 lub 6 bajtów Flash ID z zewnętrznego odczytu. Panel pokazuje kandydatów z bazy offline i odrzuca sprzeczne rozszerzenia. Ręczne ID nie jest zapisywane w raporcie. To nie jest bezpośredni odczyt kości przez komendy serwisowe.
* **Skan dokładny** (administrator) nie zapisuje danych na badanym dysku. Puste pole rozmiaru = zakres dysku zaokrąglony w dół do 4 KiB. Krótkie i błędne odczyty są ponawiane mniejszymi blokami. Odczyty główne od 250 ms są porównywane z drugim odczytem; zmiany mogą pochodzić od aktywnych aplikacji. Zamknij je przed testem. Raport zawiera rozkład czasu odczytów i pierwszą różnicę w każdym zmienionym bloku w JSON. Prędkość dotyczy głównego odczytu, bez czasu porównania. Skan nie potwierdza pojemności.
* Do weryfikacji pojemności wybierz wolumin i test plikowy na pustym nośniku. Fałszywy kontroler może nadpisać inne pliki nawet przy zapisie w wolnym miejscu. **Diagnostyka • KASUJE**, formatowanie i surowe testy zapisu niszczą dane i partycje.

## Karty SD i rejestr CID

Wybierz kartę jako **Cały dysk**, nie jako literę dysku, i kliknij **Odczytaj CID**. W Windows program sprawdza natywne połączenie SD/MMC, a dla zgodnej karty SD pokazuje udostępnione przez system MID, OEM i nazwę produktu. To **nie jest odczyt pełnego CID**. Program nie wysyła eksperymentalnych komend do kart ani czytników USB.

Opcja **Dekoduj CID karty SD z zapisu szesnastkowego** przyjmuje 32 cyfry z zewnętrznego odczytu i sprawdza CRC7 oraz bit końcowy. Rozkodowuje m.in. numer seryjny i datę produkcji, ale nie przypisuje wklejonego CID do wybranej karty. Nie obsługuje ręcznego dekodowania CID eMMC. Na Linuksie program może pobrać 16 bajtów CID z sysfs dla natywnej karty SD/MMC, jeśli jądro je udostępnia.

## Ochrona danych
Test małych plików, IOPS oraz sonda wolnego miejsca tworzą oddzielne katalogi dla każdego uruchomienia. Polecenie `clean` sprawdza manifest, nazwy, rozmiary i pierwszy sektor plików pełnego testu przed ich usunięciem. Jeśli dane są uszkodzone lub nie rozpoznano plików, program może odmówić sprzątania. Wtedy zachowaj kopię i przenieś nierozpoznane pliki poza katalog `FlashTester`. Podkatalogi pozostawione przez wcześniejsze wersje nie są automatycznie kasowane. Ta ochrona nie zapobiega nadpisaniu danych przez wadliwy lub fałszywy kontroler.

**Używaj aplikacji z rozwagą. Autor nie ponosi odpowiedzialności za szkody, utratę danych ani uszkodzenie sprzętu wynikające z używania aplikacji. Przed testem wykonaj kopię zapasową i dokładnie sprawdź, który dysk został wybrany.**

## Pomiar prędkości
- Wybierz **Prędkość Flash** na woluminie (odczyt i zapis plików w wolnym miejscu) albo **Prędkość odczytu** na dysku fizycznym (tylko odczyt, uprawnienia administratora).
- Wybierz próbkę 256 MiB, 1 GiB, 4 GiB lub 16 GiB albo wpisz rozmiar samodzielnie. Dostępne miejsce może ograniczyć rzeczywisty zakres. Oś X pokazuje pozycję w próbce, oś Y pokazuje MB/s. Zielony = odczyt, niebieski = zapis. Wynik dotyczy całej ścieżki I/O, w tym kontrolera i interfejsu. Nie potwierdza pojemności ani typu komórek.
- Przyciski **PL** i **EN** na górnym pasku przełączają język bez restartu. Preferencja jest zapisywana w profilu użytkownika, nie na badanym USB.
- Dane katalogu Flash mają osobne informacje o licencjach w `src/flash-data/NOTICE.txt`. Wbudowane informacje wyświetli `USBTester-PL-0.4.8-win64.exe catalog NOTICE`.

## Budowanie i sprawdzanie
Rust stable, Cargo i narzędzia kompilacyjne Windows: `cargo test --locked`, `cargo build --release --locked`. Wynik: `target/release/flashtester.exe`. Testy symulacyjne i Wine nie zastępują prób z fizycznym nośnikiem na Windows 11. Nie używaj skryptów testowych VHD na rzeczywistych dyskach.

---

# English

USBTester PL 0.4.8 is an independent, portable Windows 11 x64 adaptation of [FlashTester 0.4.1](https://github.com/Dissimilis/FlashTester/tree/206380abd9e96346afa4cf42c850417ebde5fa1e), licensed under MIT (see `LICENSE`). The main interface and benchmark chart can be switched between Polish and English. Some raw driver diagnostics, CLI output, and exported reports retain their original format. [`UPSTREAM.md`](UPSTREAM.md) describes the base project.

## Getting started

Download `USBTester-PL-0.4.8-win64.exe` from [Releases](https://github.com/donald7373/USBTester-PL/releases/tag/v0.4.8). It is a single unsigned executable; no installer is needed. The GUI requires OpenGL. Run it from a local computer drive. Back up important files before testing.

- **Controller and NAND:** Select a physical drive. VID/PID and model strings are clues, not proof of the controller or NAND chip. The offline catalogue can match detected model text or a manually supplied Flash ID. Manual IDs are not saved to reports. The app does not issue vendor service commands to read the flash chip directly.
- **Thorough scan:** This administrator-level scan reads the physical disk and does not write to it. Leave the size field empty to scan the available range rounded down to 4 KiB. Short or failed reads are retried with smaller blocks. Main reads taking at least 250 ms are compared with a second read; close applications that may modify the disk. JSON reports include latency distribution and the first difference in each changed block. Scan speed excludes comparison time. A read scan does not verify capacity.
- **Capacity verification:** Select a volume and run the file-based test on an empty drive. A counterfeit controller may overwrite existing files even when the test writes only to free space. **Diagnostics marked ERASES**, formatting, and raw write tests destroy data and partitions.

## SD cards and CID

Select the card as **Whole disk**, not by drive letter, and choose **Read CID**. On Windows, the app checks for a native SD/MMC connection. For a compatible SD card it may show the MID, OEM/application ID, and product name provided by Windows. This is **not a read of the complete CID register**. The app does not send experimental card commands or issue them through USB readers.

**Decode an SD CID from hex** accepts 32 hexadecimal digits obtained with an external reader and checks CRC7 and the end bit. It can decode fields such as the serial number and manufacture date, but it does not associate pasted data with the selected card. Manual eMMC CID decoding is not supported. On Linux, the app can read the kernel-cached 16-byte CID from sysfs for a native SD/MMC card when the kernel exposes it.

## Data safety

Small-file, IOPS, and free-space probe runs use separate per-run folders. The `clean` command validates the manifest, filenames, sizes, and first sectors of full-test files before deleting them. If data are damaged or unrecognized files are present, cleanup may be refused. Back up the data and move unrecognized files outside the `FlashTester` folder before retrying. Folders left by older versions are not automatically deleted. These safeguards cannot prevent a faulty or counterfeit controller from overwriting data.

**Use this application with care. The author accepts no responsibility for damage, data loss, or hardware failure resulting from use of the application. Back up your data and carefully verify the selected drive before testing.**

## Flash speed benchmark

Choose **Flash speed** on a volume (file-based reads and writes in free space), or **Read speed** on a physical disk (read-only; administrator rights required). Select a 256 MiB, 1 GiB, 4 GiB, or 16 GiB sample, or enter a custom size. Available free space may limit the actual range. The X-axis shows position in the sample and the Y-axis shows MB/s. Green is read; blue is write. Results cover the whole I/O path, including the controller and interface, and do not establish the true capacity or NAND cell type. Use the **PL** and **EN** buttons on the top bar to switch languages without restarting; the preference is stored in the user profile, not on the tested USB drive.

Flash catalogue attribution and licence terms are in [`src/flash-data/NOTICE.txt`](src/flash-data/NOTICE.txt). The bundled notice can also be displayed with `USBTester-PL-0.4.8-win64.exe catalog NOTICE`.

## Build and verification

Use stable Rust, Cargo, and Windows build tools: `cargo test --locked` and `cargo build --release --locked`. The output is `target/release/flashtester.exe`. Simulation and Wine tests do not replace testing with physical storage on Windows 11. Do not run VHD test scripts against real disks.
