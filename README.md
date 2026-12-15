# Plan2DXF

**Dal disegno architettonico al DXF, con muri e quote sui loro layer.**
Plugin per [Open CAD Studio](https://github.com/HakanSeven12/OpenCADStudio),
**utilizzabile anche senza**: nel browser oppure da riga di comando.

> 🇬🇧 *From an architectural drawing (PDF, later scans and photocopies) to DXF,
> with walls and dimensions on their own layers. A plugin for Open CAD Studio
> that also works without it: in the browser or from the command line.*

> **Versione di test (0.x).** Oggi legge i **PDF vettoriali** stampati da un CAD
> e li porta a grandezza reale seguendo i valori delle quote. Dalle **scansioni**
> (JPG, PNG, TIFF, PDF scansionati) ricava già muri e linee, raddrizzando il foglio;
> la lettura dei numeri delle quote nelle scansioni è il prossimo passo.
> Le altre funzioni sono in arrivo: vedi [Programma dei lavori](#programma-dei-lavori).

## Tre modi di usarlo, un solo motore

| Come | Cosa serve | Per chi |
|---|---|---|
| **Nel browser** | Niente da installare: apri la pagina e trascina il PDF. Il file **non lascia il tuo computer**, perché la conversione avviene nel browser. | Chi vuole solo il DXF, con qualsiasi CAD |
| **Plugin per Open CAD Studio** | In Open CAD Studio: `PLUGINS` → *Add repository* → `Macchecaspita/opencad-plan2dxf` → *Install*, poi riavvia. Scheda **Plan2DXF** → *Importa disegno*. | Chi lavora in Open CAD Studio |
| **Riga di comando** | Il programma `plan2dxf` dalla pagina delle [release](https://github.com/Macchecaspita/opencad-plan2dxf/releases). | Conversioni di molti file in una volta |

Pagina web: **https://macchecaspita.github.io/opencad-plan2dxf/**

```powershell
plan2dxf pianta.pdf                 # scala e unità ricavate dalle quote
plan2dxf pianta.pdf --scala 100 --unita m --solo-scala
```

## Cosa fa oggi (0.3)

Da un **PDF vettoriale**, quello che si ottiene stampando in PDF da un CAD:

- legge linee, archi e testi, anche dentro i blocchi (form XObject) e con la pagina ruotata;
- scarta le maschere bianche;
- mette sul layer **MURI** le linee della penna più pesante, se è nettamente più pesante delle altre, e le campiture piene delle sezioni dei muri;
- riconosce le **quote**: il numero (`3.45`, `345`, `3,45`), la linea di quota parallela vicino al numero, i trattini o le frecce alle estremità e le linee di richiamo. Le mette sul layer **QUOTE**. Anche le quote in catena disegnate su una sola linea: ogni valore prende il suo tratto tra due trattini;
- mette gli altri testi su **TESTI** e il resto su **ALTRO**;
- scrive un DXF R12, che si apre con qualsiasi CAD, in **millimetri reali**.

### Dalle quote alla grandezza reale

1. **Scala e unità.** Ogni quota dice quanto è lunga davvero la sua linea: il valore diviso per la lunghezza sulla carta dà la scala. L'unità (m, cm o mm) è quella che dà una scala consueta (1:50, 1:100…). Se la scala risulta vicina a una consueta entro il 2% viene arrotondata, altrimenti resta quella misurata: così una fotocopia ridotta (per esempio al 71%) esce comunque giusta. Scala e unità si possono anche indicare.
2. **Adattamento.** Il disegno viene stirato lungo X e lungo Y, tratto per tratto, perché ogni quota orizzontale e verticale misuri il suo valore. Le posizioni sono calcolate con i **minimi quadrati**: il risultato è esatto se le quote sono coerenti tra loro; se non lo sono, la differenza viene distribuita e segnalata. Fuori dalle quote il disegno mantiene la scala.
3. **Quote da verificare.** Le quote che il disegno non riesce a rispettare, o che contraddicono le altre, finiscono sul layer **QUOTE_DA_VERIFICARE** (rosso) e vengono elencate con la misura che risulta dal disegno.

### Scansioni e fotocopie

JPG, PNG, TIFF e PDF scansionati (immagini JPEG, compresse o fax bianco e nero):

1. **Inchiostro e carta.** Ogni punto è inchiostro se è nettamente più scuro della carta intorno: una fotocopia più grigia da un lato, o con un'ombra, si legge lo stesso.
2. **Raddrizzamento.** Il foglio storto (fino a ±15°) viene raddrizzato: l'angolo è quello a cui le linee del disegno si allineano meglio.
3. **Linee e muri.** Le linee orizzontali e verticali diventano segmenti, con il loro spessore. I tratti spessi (sezioni dei muri campite) vanno su MURI, quelli sottili su ALTRO. I piccoli "gradini" lungo i bordi raddrizzati vengono assorbiti.
4. **Risoluzione.** I dpi sono letti dal file (o, nei PDF, dalla dimensione dell'immagine sulla pagina); altrimenti si presume 300 dpi. Si possono indicare con `--dpi`.

Limiti di oggi per le scansioni: niente linee oblique e archi, niente correzione della prospettiva delle foto, e le quote non si leggono ancora, quindi la scala va indicata.

Limite di oggi: l'adattamento vale per tutto il foglio. Una quota orizzontale sposta le stesse X in tutta la pianta. Le quote oblique vengono solo controllate.

Quando qualcosa non si può leggere lo dice. Per esempio: tutte le linee hanno lo stesso spessore, i testi sono disegnati a linee, oppure il PDF è una scansione.

## Programma dei lavori

1. ✅ **PDF vettoriale → DXF** con layer MURI, QUOTE, TESTI e ALTRO; pagina web, riga di comando e plugin.
2. ✅ **Misure dalle quote**: scala e unità ricavate dai valori, geometria adattata perché ogni quota misuri il suo valore, elenco delle quote che si contraddicono.
3. **Scansioni e foto** (JPG, PNG, TIFF, PDF scansionati): ✅ raddrizzamento e vettorializzazione di linee orizzontali e verticali; da fare la lettura dei numeri (OCR), le linee oblique e gli archi.
4. **Fotocopie a pezzi**: più fogli A4 o A3 di una tavola A1 o A0, ricomposti in una sola tavola, anche se leggermente ruotati o rimpiccioliti.
5. **Più viste nello stesso foglio**: piante e sezioni separate e trattate una per una.
6. **Prospetti** senza quote: larghezze dalle piante e altezze dalle sezioni, con abbinamento assistito.
7. Programma desktop installabile (la stessa interfaccia della pagina web).

## Com'è fatto

```
crates/core   il motore (Rust): legge, riconosce, scrive il DXF. Non sa chi lo usa.
crates/cli    la riga di comando
crates/web    il motore per il browser (WebAssembly)
web/          la pagina web
plugin/       il collegamento a Open CAD Studio (un workspace a sé)
```

Il plugin è solo un sottile collegamento al motore. Se Open CAD Studio cambiasse
o venisse abbandonato, si tocca solo `plugin/`: pagina web e riga di comando
continuano a funzionare.

### Compilare

```powershell
cargo test --workspace                 # motore e riga di comando
.\scripts\build-web.ps1                # pagina web in web/ (serve wasm-bindgen-cli)
cd plugin; cargo build --release       # plugin per Open CAD Studio
```

Il plugin è compilato per **Open CAD Studio v2026.51 (Plugin API 66)**. Per
un'altra versione del CAD si aggiornano `rev` in `plugin/Cargo.toml` e
`api_version` in `plugin/plugin.toml`.

## Licenza

[GPL-3.0-only](LICENSE). Le licenze delle librerie incluse sono in
`THIRD_PARTY_LICENSES.txt`, allegato a ogni release.
