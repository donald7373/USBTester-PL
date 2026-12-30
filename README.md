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

## Pomiar prędkości
- Wybierz **Prędkość Flash** na woluminie (odczyt i zapis plików w wolnym miejscu) albo **Prędkość odczytu** na dysku fizycznym (tylko odczyt, uprawnienia administratora).
- Wybierz próbkę 256 MiB, 1 GiB, 4 GiB lub 16 GiB albo wpisz rozmiar samodzielnie. Dostępne miejsce może ograniczyć rzeczywisty zakres. Oś X pokazuje pozycję w próbce, oś Y pokazuje MB/s. Zielony = odczyt, niebieski = zapis. Wynik dotyczy całej ścieżki I/O, w tym kontrolera i interfejsu. Nie potwierdza pojemności ani typu komórek.
- Przyciski **PL** i **EN** na górnym pasku przełączają język bez restartu. Preferencja jest zapisywana w profilu użytkownika, nie na badanym USB.
- Dane katalogu Flash mają osobne informacje o licencjach w `src/flash-data/NOTICE.txt`. Wbudowane informacje wyświetli `USBTester-PL-0.4.8-win64.exe catalog NOTICE`.

## Budowanie i sprawdzanie
Rust stable, Cargo i narzędzia kompilacyjne Windows: `cargo test --locked`, `cargo build --release --locked`. Wynik: `target/release/flashtester.exe`. Testy symulacyjne i Wine nie zastępują prób z fizycznym nośnikiem na Windows 11. Nie używaj skryptów testowych VHD na rzeczywistych dyskach.
