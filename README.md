# ShareX Linux · XFCE Capture

XFCE Capture je neoficiální aplikace pro snímání obrazovky inspirovaná ShareX.
Je napsaná v Rustu, používá GTK 4 a běží v XFCE pod X11.

**Chceš rychle zkopírovat výřez?** Spusť `xfce-capture --region`, označ oblast
myší a pusť levé tlačítko. Obrázek můžeš hned vložit přes **Ctrl+V**.
Pokud chceš nejdřív přidat šipku nebo zakrýt část snímku, při puštění tlačítka
drž **Shift**. Po úpravách stiskni **Enter**.

## Sestavení na Arch Linuxu

Potřebuješ relaci X11, GTK 4.10 nebo novější a Rust s podporou edice 2024.

```bash
sudo pacman -S --needed base-devel git rust gtk4 curl xclip
git clone https://github.com/xap3y/sharex-linux.git
cd sharex-linux
cargo build --release --locked
./target/release/xfce-capture
```

Pro instalaci do uživatelské nabídky XFCE spusť z kořene projektu tyto příkazy.
Složka `~/.local/bin` musí být v `PATH` grafické relace.

```bash
install -Dm755 target/release/xfce-capture ~/.local/bin/xfce-capture
install -Dm644 icons/xfce-capture.png ~/.local/share/icons/hicolor/256x256/apps/xfce-capture.png
install -Dm644 xfce-capture.desktop ~/.local/share/applications/xfce-capture.desktop
```

## Spuštění

| Příkaz | Co otevře |
| --- | --- |
| `xfce-capture` | Historii snímků, nastavení akcí a správu serverů |
| `xfce-capture --region` | Výběr obdélníku, elipsy nebo oblasti od ruky |
| `xfce-capture --fullscreen` | Editor s vybranou celou plochou |

Pro klávesu **Print** otevři v XFCE **Nastavení → Klávesnice → Klávesové zkratky aplikací**
a přiřaď jí příkaz `xfce-capture --region`.

S doplňkem **Status Tray** zůstane po zavření hlavního okna v panelu ikona.
Levým tlačítkem otevřeš historii, pravým vyvoláš nabídku snímání a ukončení.

## Co se stane po pořízení snímku

V části **Actions after capture** můžeš zapnout libovolnou kombinaci akcí.
Při prvním spuštění je zapnuté jen kopírování obrázku.

| Volba | Výsledek |
| --- | --- |
| **Save to file** | Uloží PNG do složky zvolené přes **Save folder**. |
| **Upload to host** | Odešle PNG na aktivní server a zobrazí odkaz v historii. |
| **Copy to clipboard** | Vloží do schránky obrázek. |
| **Copy file** | Vloží do schránky soubor, který můžeš vložit třeba do Thunaru. |

Pokud zapneš obě možnosti kopírování, cílová aplikace si vybere formát.
Bez trvalého uložení odkazuje **Copy file** na soubor v historii.

Historie uchovává posledních 30 snímků a jejich odkazy v
`~/.cache/xfce-capture/history/` i při vypnutém **Save to file**.
Tlačítko **Clear history** vymaže mezipaměť. Samostatně uložené soubory zůstanou ve zvolené složce.

### Přidání serveru

1. Klikni na **Add host**. Zadej název, adresu endpointu pro HTTP POST a název pole pro soubor v `multipart/form-data`. Výchozí pole je `file`.
2. Pokud server vyžaduje ověření, vyplň název a hodnotu HTTP hlavičky podle dokumentace serveru.
3. Pro odpověď s odkazem v prostém textu nebo v JSON poli `url` nech **JSON URL path** prázdné. Pro odpověď `{"data":{"url":"https://example.org/image.png"}}` zadej `data.url`.
4. Klikni na **Save and select host** a zapni **Upload to host**. Cíl dalších snímků přepneš v seznamu **Upload host**.

Nastavení včetně autorizačních hlaviček se ukládá v čitelné podobě do
`~/.config/xfce-capture/settings.json` s právy `0600`. Umístění nastavení
a historie respektuje `XDG_CONFIG_HOME` a `XDG_CACHE_HOME`.

## Klávesy při snímání

| Klávesa | Akce |
| --- | --- |
| Shift při puštění myši | Ponechat výběr otevřený pro úpravy |
| Enter | Spustit nastavené akce |
| Ctrl+C / Ctrl+S | Zkopírovat obrázek / uložit PNG přes dialog |
| Tab / Ctrl+A | Vrátit se k výběru obdélníku / vybrat celou plochu |
| Ctrl+Z / Ctrl+Y | Vrátit / zopakovat anotaci |
| R / E / L / A / F | Obdélník / elipsa / čára / šipka / volná ruka |
| T / N / H | Text / číslo kroku / zvýraznění |
| B / P / M | Rozmazání / pixelace / lupa |
| Esc / pravé tlačítko | Zrušit tah nebo zavřít výběr |

V nabídce ozubeného kola můžeš vypnout **Run actions on mouse release**.
Výběr existujících anotací, vkládání obrázků, samolepky, razítko kurzoru
a chytrá guma jsou zatím v liště neaktivní.

## Licence a původ

Projekt používá GNU GPL verze 3 nebo novější (`GPL-3.0-or-later`).
ShareX © 2007–2026 ShareX Team. Autorem sady ikon Fugue je Yusuke Kamiyamane.

Při distribuci binárek přilož licenci a oznámení autorů a zpřístupni úplný
odpovídající zdrojový kód daného sestavení včetně potřebných závislostí
a pokynů k sestavení podle § 6 GPLv3. Pro vydání na GitHubu přilož zdrojový
archiv ze stejné revize přímo k binárce.

[Úplný text licence](LICENSE) · [Autoři, zdroje a změny z 19. 12. 2026](NOTICE.md)
