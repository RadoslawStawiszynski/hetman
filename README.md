# Hetman

**Szachy w przeglądarce z silnikiem napisanym w Rust i skompilowanym do WebAssembly.**
Cała gra działa po stronie klienta: bez serwera, bez zewnętrznego API, hostowana jako statyczna strona (GitHub Pages).

![Hetman: tryb trenera](docs/screenshots/desktop-trainer.png)

> *English summary below.*

## Czym jest

Hetman wyrasta z porzuconego, niedziałającego szkicu w Pythonie (sieć neuronowa trenowana na losowych partiach, kod
wygenerowany i niezrozumiany). Zostawiłem z niego tylko pomysł: *szachy + ocena pozycji + AI*. Wszystko inne napisałem od zera
i rozumiem co do linijki: silnik klasyczny (alfa-beta), który da się zweryfikować testami, zamiast sieci, której nie da się
sprawdzić.

To projekt do portfolio: pokazuje programowanie systemowe w Rust, kompilację do WASM, pracę z Web Workerem i dopracowany
interfejs w TypeScript bez frameworka.

## Funkcje

- **Silnik w Rust**: pełna generacja legalnych ruchów (roszady, bicie w przelocie, promocje, szach, mat, pat),
  remis przez regułę 50 ruchów, trzykrotne powtórzenie i niewystarczający materiał; import/eksport **FEN**, eksport **PGN**
  (z notacją SAN i znacznikami `+`/`#`), import **PGN** (`Game::from_pgn`), parsowanie notacji SAN (`parse_san`),
  diagnostyka generacji ruchów (`perft_divide`).
- **Wyszukiwanie**: negamax z alfa-beta (PVS), iteracyjne pogłębianie, tablica transpozycji (Zobrist 64-bit), sortowanie
  ruchów (ruch z tablicy, MVV-LVA, ruchy zabójcze, heurystyka historii), wyszukiwanie spokojne (quiescence), null-move,
  LMR, rozszerzenie szacha, limit czasu. **5 poziomów trudności.**
- **Tryb trenera**: po każdym Twoim ruchu silnik ocenia go na głębokości 8, pokazuje zmianę oceny
  (np. `+0.2 → −8.5`), klasyfikację (najlepszy / dobry / niedokładność / błąd / poważny błąd), zdanie po ludzku
  („Ten ruch oddaje hetmana. Po Nxh5 przeciwnik zyskuje materiał. Lepiej: e5.”), najlepszą alternatywę ze strzałką na planszy,
  pasek oceny oraz znaczniki `?!` `?` `??` w zapisie partii. Jest też przycisk **Podpowiedź**.
- **Interfejs**: własne figury SVG, przeciąganie (drag & drop) i klik-klik, podświetlanie legalnych ruchów, ostatniego
  ruchu i szacha, lista ruchów z nawigacją, cofanie, obracanie planszy, wybór koloru i poziomu, okno promocji,
  opcjonalne dźwięki (syntezowane, bez plików audio), kopiowanie/pobieranie PGN, wczytywanie FEN.
- **Silnik w Web Workerze**: interfejs nie zawiesza się podczas myślenia (test e2e mierzy max. przerwę klatki ~17 ms przy
  poziomie 5). Drugi worker liczy analizy trenera równolegle z odpowiedzią silnika.
- **Dostępność**: pełna obsługa z klawiatury (strzałki przesuwają fokus po planszy, Enter/Spacja wybiera i rusza,
  Esc anuluje), pole tekstowe na ruchy (`e4`, `Nf3`, `O-O`, `e2e4`), etykiety ARIA dla pól, region `aria-live`
  ogłaszający ruchy, link „przejdź do szachownicy”, respektowanie `prefers-reduced-motion`.
  Nawigacja po historii: `Alt+←/→` lub strzałki poza planszą.
- **Język**: interfejs po polsku z przełącznikiem na angielski.
- **Statyczny build** gotowy na GitHub Pages (`base: './'`).

## Architektura silnika (`engine/`)

| Moduł | Zawartość |
|---|---|
| `board.rs` | plansza 64 pola (mailbox), 16-bitowy `Move`, tablice skoczka/króla, wykrywanie ataków, generacja pseudo-legalna + filtr legalności metodą *copy-make*, `make`/`make_null`, FEN, perft |
| `zobrist.rs` | klucze haszujące generowane w czasie kompilacji (SplitMix64), hasz aktualizowany przyrostowo; pole bicia w przelocie liczy się tylko, gdy bicie jest możliwe (poprawne powtórzenia) |
| `game.rs` | historia partii z cofaniem, wykrywanie remisów, SAN (z ujednoznacznianiem), PGN |
| `eval.rs` | materiał + tablice wartości pól (Michniewski, król ze zmieszaną fazą gry), para gońców, podwójne/izolowane/wolne piony, wieże na liniach otwartych |
| `search.rs` | negamax/PVS, iteracyjne pogłębianie, TT (2^19 wpisów), MVV-LVA, killers, history, quiescence z przycinaniem delta, null-move, reverse futility, LMR, rozszerzenie szacha, mate-distance pruning, wykrywanie powtórzeń na ścieżce, limity czasu i węzłów |
| `trainer.rs` | porównanie ruchu gracza z najlepszym, klasyfikacja po utracie w centypionach, wykrywanie wzorców (oddany materiał, dopuszczony mat, przegapiony mat/bicie); wynik jest neutralny językowo, teksty buduje UI |
| `wasm.rs` | API dla JS (`wasm-bindgen`): `WasmGame` (reguły, na wątku głównym) i `HetmanEngine` (wyszukiwanie, w workerze); dane przechodzą jako napisy/JSON |
| `uci.rs` | interfejs **UCI** (protokół tekstowy): `uci`, `isready`, `ucinewgame`, `position`, `go` (`depth`, `movetime`, `wtime`/`btime`/`winc`/`binc`), `quit`; wyszukiwanie jest synchroniczne, więc bez `go infinite` i `stop` – wystarcza do partii w Cute Chess, Arena i innych GUI |

**Poziomy trudności.** Słabsze poziomy łączą małą głębokość z deterministycznym szumem w ocenie (zależnym od hasza pozycji),
dzięki czemu popełniają „ludzkie” błędy zamiast grać losowo:

| Poziom | Nazwa | Głębokość | Czas | Szum oceny |
|---|---|---|---|---|
| 1 | Początkujący | 1 | 0,2 s | ±220 cp |
| 2 | Amator | 2 | 0,3 s | ±90 cp |
| 3 | Klubowy | 4 | 0,8 s | ±25 cp |
| 4 | Zaawansowany | 8 | 1,5 s | brak |
| 5 | Maksymalny | do 64 | 3,5 s | brak |

## Weryfikacja: perft

Liczby węzłów drzewa legalnych ruchów muszą zgadzać się z wartościami referencyjnymi
([Chess Programming Wiki](https://www.chessprogramming.org/Perft_Results)). Testy w `engine/tests/perft.rs` – wszystkie przechodzą.

| Pozycja | Głębokość 1 | 2 | 3 | 4 | 5 |
|---|---:|---:|---:|---:|---:|
| Startowa | 20 | 400 | 8 902 | 197 281 | 4 865 609 |
| Kiwipete (`r3k2r/p1ppqpb1/…`) | 48 | 2 039 | 97 862 | 4 085 603 | 193 690 690 ¹ |
| Pozycja 3 (końcówka, bicie w przelocie) | 14 | 191 | 2 812 | 43 238 | 674 624 |
| Pozycja 4 (promocje, roszady) | 6 | 264 | 9 467 | 422 333 | – |
| Pozycja 4, lustrzana | 6 | 264 | 9 467 | 422 333 | – |
| Pozycja 5 | 44 | 1 486 | 62 379 | 2 103 487 | – |
| Pozycja 6 | 46 | 2 079 | 89 890 | 3 894 594 | – |

¹ test `#[ignore]` (długi); startowa głębokość 6 = **119 060 324**, także `#[ignore]`. Uruchamianie:
`cargo test --release -- --ignored` (oba przechodzą, łącznie ok. 5,5 s na 312 mln węzłów).

Poza perftem są testy reguł (FEN w obie strony, spójność hasza przyrostowego, roszady przez szacha, bicie w przelocie,
promocje, pat, mat błazna, powtórzenia, 50 ruchów, materiał, SAN, PGN), testy wyszukiwania (mat w 1 i w 2, bicie za darmo,
unikanie pata) i testy trenera.

## Szybkość i siła (pomiar, nie obietnica)

- Wyszukiwanie: ok. **3,2 mln węzłów/s** natywnie, ok. **2,7 mln węzłów/s** w WebAssembly (Node 24, pomiar własny).
  Z pozycji startowej poziom 5 dociera do głębokości 14 w ok. 2 s.
- Perft 5 z pozycji startowej w WASM: 178 ms.
- Mecze silnika z samym sobą (`cargo run --release --example bench`, 150 ms/ruch, 6 partii na parę): poziom wyższy
  wygrywa z niższym w praktyce wszystkie partie (1–2, 2–3, 3–4); poziomy 4 i 5 przy tym limicie czasu różnią się tylko
  pojedynczymi partiami.
- **Siła w Elo nie była kalibrowana** wobec silników z oficjalnym rankingiem (brak go w środowisku). Subiektywnie poziom 5 to
  mocny gracz klubowy; to wrażenie, nie wynik pomiaru.

## Uruchamianie

Wymagania: Rust (rustup) z celem `wasm32-unknown-unknown`, `wasm-bindgen-cli 0.2.130`, Node 20+.

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130

./scripts/build-wasm.sh          # Rust -> WASM -> web/src/wasm/
cd web && npm install
npm run dev                      # serwer deweloperski (Vite)
npm run build                    # typecheck + statyczny build do web/dist/
```

Wszystko naraz: `./scripts/build-all.sh`.

### Testy i kontrola jakości

```bash
cd engine
cargo test                       # reguły, perft (do gł. 5), wyszukiwanie, trener
cargo test --release -- --ignored   # ciężkie perfty (Kiwipete 5, start 6)
cargo clippy --all-targets -- -D warnings
cargo fmt --check
cargo run --release --example bench    # szybkość i mecze poziomów
cargo run --release --example uci      # interfejs UCI – podłącz Hetmana jako zewnętrzny silnik w Cute Chess lub Arena

node scripts/verify-wasm.mjs     # ładuje zbudowany WASM w Node: perft, ruch silnika, trener
node scripts/e2e.mjs             # headless Chrome na zbudowanej stronie (npm run build najpierw)
node scripts/e2e.mjs --shots     # j.w. + odświeża zrzuty w docs/screenshots/
```

`e2e.mjs` używa `playwright-core` i systemowego Chrome/Chromium (zmienna `CHROME` wskazuje inną ścieżkę), nic nie pobiera.

## Wdrożenie na GitHub Pages

Strona jest w pełni statyczna: wynik `web/dist/` można wrzucić na dowolny hosting. Plik
`.github/workflows/pages.yml` buduje i publikuje ją na GitHub Pages (fmt, clippy i testy Rust → WASM → Vite →
`deploy-pages`). W ustawieniach repozytorium: *Settings → Pages → Source: GitHub Actions*. Workflow nie był uruchamiany
(repozytorium jest tylko lokalne), więc to jedyny element niesprawdzony w praktyce.

## Struktura

```
engine/    crate Rust (lib + cdylib), testy, przykład bench
web/       Vite + TypeScript: UI, worker, i18n, figury SVG
scripts/   build-wasm.sh, build-all.sh, verify-wasm.mjs, e2e.mjs
docs/screenshots/
```

## Licencja i uwagi

MIT. Figury SVG narysowałem sam (`web/src/pieces.ts`), dźwięki są syntezowane w przeglądarce. Tablice wartości pól pochodzą z
publicznie opisanej „Simplified Evaluation Function” Tomasza Michniewskiego. Projekt portfolio, nie produkt.

## Znane ograniczenia

- Brak księgi debiutów i tablic końcówek: silnik gra wyłącznie z przeszukiwania i oceny statycznej.
- Poziom trenera zależy od głębokości 8 (1,5 s): wskazówki są heurystyczne (oddany materiał, mat, przegapione bicie),
  nie wyczerpująca analiza taktyczna.
- Remis „niewystarczający materiał” obejmuje K vs K, K+lekka figura vs K i gońce jednego koloru; pozostałe martwe pozycje
  nie są wykrywane.
- Dźwięki nie były odsłuchiwane (brak audio w środowisku testowym), tylko sprawdzone, że nie rzucają błędów.
- Nie ma gry dwuosobowej, zegara ani zapisu stanu partii między odświeżeniami (zapamiętywane są tylko ustawienia).

---

# English summary

**Hetman** is a browser chess game whose engine is written in **Rust** and compiled to **WebAssembly**; everything runs
client-side and ships as a static site (GitHub Pages workflow included). It grew out of an abandoned Python attempt
(neural net trained on random games) – only the idea survived, the code is new.

- **Engine**: full legal move generation (castling, en passant, promotion, check/mate/stalemate, 50-move, threefold,
  insufficient material), FEN import/export, PGN import/export with SAN, `parse_san`, `perft_divide`. Verified by
  **perft** against published node counts (start position to depth 6 = 119,060,324; Kiwipete to depth 5 = 193,690,690;
  positions 3–6) – see the table above. A **UCI** protocol interface (`cargo run --release --example uci`) allows
  plugging Hetman into Cute Chess, Arena, or any other UCI-compatible GUI.
- **Search**: negamax/PVS alpha-beta, iterative deepening, Zobrist transposition table, MVV-LVA + killers + history
  ordering, quiescence, null-move, LMR, check extensions, time limit; 5 difficulty levels (depth caps plus deterministic
  evaluation noise for the weak ones).
- **Coach mode**: after each move it shows the evaluation change, a plain-language hint ("this hangs your queen; better: e5"),
  the best alternative as an arrow, an eval bar, and `?!`/`?`/`??` marks in the move list.
- **UI**: custom SVG pieces, drag & drop and click-to-move, legal-move highlights, move list with navigation, undo,
  flip, colour/level choice, promotion dialog, optional synthesised sounds, PGN/FEN I/O. The engine runs in a
  **Web Worker** (measured max frame gap 17 ms while searching). Keyboard-accessible with ARIA labels and a live region.
  Polish UI with an English toggle.
- **Speed**: about 3.2 M nodes/s native and 2.7 M nodes/s in WASM; depth 14 from the start position in about 2 s.
  Elo strength was **not** calibrated against rated engines.
- **Build**: `./scripts/build-all.sh` (needs Rust + `wasm32-unknown-unknown` + `wasm-bindgen-cli 0.2.130` + Node).
  Checks: `cargo test`, `cargo clippy -- -D warnings`, `cargo fmt --check`, `node scripts/verify-wasm.mjs`,
  `node scripts/e2e.mjs`.
- This is a portfolio piece, MIT licensed. The deploy workflow has not been run (no remote repository by design).

![Mobile](docs/screenshots/mobile.png)
