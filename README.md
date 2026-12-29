# USBTester PL 0.4.2 • Windows 11 x64

Niezależna modyfikacja [FlashTester 0.4.1](https://github.com/Dissimilis/FlashTester/tree/206380abd9e96346afa4cf42c850417ebde5fa1e), licencja MIT (zobacz LICENSE). Nowe panele po polsku, reszta interfejsu i CLI głównie po angielsku. [Dokumentacja oryginału](UPSTREAM.md) dotyczy wersji bazowej, w tym jej wydań i testów.

## Uruchomienie
Pobierz USBTester-PL-0.4.2-win64.exe z Releases. Jeden niepodpisany plik, bez instalatora. GUI wymaga OpenGL. Uruchom z dysku komputera. Przed testami skopiuj ważne pliki na inny dysk.

* Wybierz dysk fizyczny → **Kontroler i NAND**. VID/PID to wskazówka, nie dowód. Program szuka oznaczeń modeli w opisach urządzenia i pól `NAND:` lub `FLASHID=` z ciągłym ID. Jeśli ich nie ma, wklej 4 lub 6 bajtów Flash ID z zewnętrznego odczytu. Panel pokazuje kandydatów z bazy offline i odrzuca sprzeczne rozszerzenia. Ręczne ID nie jest zapisywane w raporcie. To nie jest bezpośredni odczyt kości przez komendy serwisowe.
* **Skan dokładny** (administrator) nie zapisuje danych na badanym dysku. Puste pole rozmiaru = zakres dysku zaokrąglony w dół do 4 KiB. Krótkie i błędne odczyty są ponawiane mniejszymi blokami. Odczyty główne od 250 ms są porównywane z drugim odczytem; zmiany mogą pochodzić od aktywnych aplikacji. Zamknij je przed testem. Raport zawiera rozkład czasu odczytów i pierwszą różnicę w każdym zmienionym bloku w JSON. Prędkość dotyczy głównego odczytu, bez czasu porównania. Skan nie potwierdza pojemności.
* Do weryfikacji pojemności wybierz wolumin i test plikowy na pustym nośniku. Fałszywy kontroler może nadpisać inne pliki nawet przy zapisie w wolnym miejscu. **Diagnostyka • KASUJE**, formatowanie i surowe testy zapisu niszczą dane i partycje.

## Budowanie i sprawdzanie
Rust stable, Cargo i narzędzia kompilacyjne Windows: `cargo test --locked`, `cargo build --release --locked`. Wynik: `target/release/flashtester.exe`. Testy symulacyjne i Wine nie zastępują prób z fizycznym nośnikiem na Windows 11. Nie używaj skryptów testowych VHD na rzeczywistych dyskach.
