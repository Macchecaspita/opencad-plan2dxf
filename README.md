# Plan2DXF

**Dal disegno architettonico al DXF, con muri, quote e retini sui loro layer.**
Plugin per [Open CAD Studio](https://github.com/HakanSeven12/OpenCADStudio),
**utilizzabile anche senza**: nel browser oppure da riga di comando.

> 🇬🇧 *From an architectural drawing (PDF, later scans and photocopies) to DXF,
> with walls, dimensions and hatches on their own layers, keeping the colours and widths of the pens. A plugin for Open CAD Studio
> that also works without it: in the browser or from the command line.*

> **Versione di test (0.x).** Oggi legge i **PDF vettoriali** stampati da un CAD
> e li porta a grandezza reale seguendo i valori delle quote. Dalle **scansioni**
> (JPG, PNG, TIFF, PDF scansionati) ricava già muri, linee e scritte, raddrizzando il foglio;
> nelle scansioni legge anche i valori delle quote (OCR) e ne ricava la scala.
> Le altre funzioni sono in arrivo: vedi [Programma dei lavori](#programma-dei-lavori).

## Quattro modi di usarlo, un solo motore

| Come | Cosa serve | Per chi |
|---|---|---|
| **Programma Plan2DXF** (`plan2dxf.html`) | Un solo file, da aprire con Edge o Chrome: niente da installare, funziona anche senza internet. Il file del disegno **non lascia il tuo computer**. Ti guida in quattro passi: apri, scegli la parte da ricalcare, conferma le quote una per una, controlla il risultato sovrapposto all'originale ed esporta. | Chiunque, con qualsiasi CAD |
| **ProgeCAD, CMS IntelliCAD** (e AutoCAD con AutoLISP) | Carica `cad/plan2dxf.lsp` con APPLOAD. `P2DXF_APRI` apre il programma; `P2DXF` inserisce nel disegno il file `.p2d` esportato: linee e testi sui loro layer, le quote disegnate dal CAD con lo stile di quota corrente. | Chi lavora in un CAD IntelliCAD |
| **Plugin per Open CAD Studio** | In Open CAD Studio: `PLUGINS` → *Add repository* → `Macchecaspita/opencad-plan2dxf` → *Install*, poi riavvia. Scheda **Plan2DXF** → *Importa disegno*; per un PDF di più fogli una finestra chiede quale importare, oppure tutti. | Chi lavora in Open CAD Studio |
| **Riga di comando** | Il programma `plan2dxf` dalla pagina delle [release](https://github.com/Macchecaspita/opencad-plan2dxf/releases). | Conversioni di molti file in una volta |

Pagina web (lo stesso programma, sempre aggiornato): **https://macchecaspita.github.io/opencad-plan2dxf/**

### Le quote, una per una

Nelle scansioni i numeri si leggono male e le linee di quota disegnate a mano
non arrivano sempre dove devono. Per questo il programma **propone** le quote
che trova e sei tu a confermarle:

- il valore letto è già scritto: Invio per confermarlo, oppure lo correggi;
- accanto c'è quanto la quota misura sul disegno, alla scala delle quote già
  confermate, in rosso se non torna: trascina i suoi estremi sugli spigoli giusti;
- una quota che non serve si scarta; una che manca si aggiunge con due clic;
- le catene i cui parziali non danno il totale vengono segnalate subito;
- il lavoro si salva e si riprende (*Salva le quote*).

Solo dopo il disegno viene portato a grandezza reale con le misure confermate.

```powershell
plan2dxf pianta.pdf                 # scala e unità ricavate dalle quote
plan2dxf pianta.pdf --scala 100 --unita m --solo-scala
```

## Cosa fa oggi (0.10)

Da un **PDF vettoriale**, quello che si ottiene stampando in PDF da un CAD:

- legge linee, archi e testi, anche dentro i blocchi (form XObject) e con la pagina ruotata;
- scarta le maschere bianche;
- mette sul layer **MURI** le linee della penna più pesante, se è nettamente più pesante delle altre, e le campiture piene delle sezioni dei muri;
- riconosce le **quote**: il numero (`3.45`, `345`, `3,45`), la linea di quota parallela vicino al numero, i trattini o le frecce alle estremità e le linee di richiamo. Le mette sul layer **QUOTE**. Anche le quote in catena disegnate su una sola linea: ogni valore prende il suo tratto tra due trattini;
- riconosce i **retini** e li mette sul layer **RETINI** (vedi sotto);
- mette gli altri testi su **TESTI** e il resto su **ALTRO**;
- ogni linea conserva **spessore e colore** della sua penna;
- scrive un DXF R2000, che si apre con qualsiasi CAD attuale, in **millimetri reali**.

### Spessori, colori e retini

- **Spessori.** Lo spessore di ogni penna nel PDF diventa lo spessore della linea nel DXF, arrotondato al più vicino tra quelli standard dei CAD (0,09 · 0,18 · 0,25 · 0,35 · 0,50 mm…). Nel DXF la visualizzazione degli spessori è già attiva.
- **Colori.** Ogni linea e ogni campitura porta il suo colore esatto (colore RGB, con accanto il colore indice più vicino per i programmi che non leggono l'RGB). Il nero è scritto come colore 7, che il CAD mostra nero su sfondo bianco e bianco su sfondo nero.
- **Campiture colorate.** Le aree piene colorate (intonaci, laterizi, vetri, coperture…) diventano retini pieni (HATCH) sul layer RETINI, con il loro colore e con i fori (per esempio le finestre in un intonaco). Le campiture nere o grigie abbastanza grandi restano sezioni di muro, su MURI.
- **Retini a tratteggio.** I motivi disegnati a linee (tegole, mattoni, puntinati…) si riconoscono perché sono fatti di tanti tratti corti uguali, vicini tra loro. Le loro linee vanno sul layer RETINI, compresi i pezzi tagliati al bordo del motivo. Pochi tratti uguali e distanti, come i trattini delle quote o le lettere di un titolo, non sono un retino.

Limiti di oggi: i retini a tratteggio restano linee sul layer RETINI, non diventano un HATCH a motivo. I riempimenti che il CAD ha disegnato con linee fitte (tapparelle, telai scuri) vengono presi anch'essi come retini. Le sezioni dei muri colorate (per esempio in rosso o in giallo per nuove costruzioni e demolizioni) finiscono su RETINI e non su MURI.

### Dalle quote alla grandezza reale

1. **Scala e unità.** Ogni quota dice quanto è lunga davvero la sua linea: il valore diviso per la lunghezza sulla carta dà la scala. L'unità (m, cm o mm) è quella che dà una scala consueta (1:50, 1:100…). Se la scala risulta vicina a una consueta entro il 2% viene arrotondata, altrimenti resta quella misurata: così una fotocopia ridotta (per esempio al 71%) esce comunque giusta. Scala e unità si possono anche indicare.
2. **Adattamento.** Il disegno viene stirato lungo X e lungo Y, tratto per tratto, perché ogni quota orizzontale e verticale misuri il suo valore. Le posizioni sono calcolate con i **minimi quadrati**: il risultato è esatto se le quote sono coerenti tra loro; se non lo sono, la differenza viene distribuita e segnalata. Fuori dalle quote il disegno mantiene la scala.
3. **Quote da verificare.** Le quote che il disegno non riesce a rispettare, o che contraddicono le altre, finiscono sul layer **QUOTE_DA_VERIFICARE** (rosso) e vengono elencate con la misura che risulta dal disegno.

### Scansioni e fotocopie

JPG, PNG, TIFF e PDF scansionati (immagini JPEG, compresse o fax bianco e nero):

1. **Inchiostro e carta.** Ogni punto è inchiostro se è nettamente più scuro della carta intorno: una fotocopia più grigia da un lato, o con un'ombra, si legge lo stesso.
2. **Raddrizzamento.** Il foglio storto (fino a ±15°) viene raddrizzato: l'angolo è quello a cui le linee del disegno si allineano meglio.
3. **Scritte e timbri.** Le lettere vicine e della stessa altezza (anche scritte in verticale) formano parole: vanno sul layer TESTI così come sono disegnate, senza confondersi col disegno. Timbri e marche da bollo vengono lasciati fuori.
4. **Linee.** I tratti spessi (sezioni dei muri campite) diventano campiture su MURI. Il resto viene assottigliato fino alla sua linea di mezzo e seguito: le linee escono dritte a qualsiasi angolo, con il loro spessore; i pezzi di una linea interrotta da una fotocopia sbiadita vengono riuniti.
5. **Muri a due linee.** Nei disegni a mano i muri sono due linee con il bianco in mezzo: due linee parallele affacciate, a distanza di spessore di muro e senza nulla in mezzo, vanno su MURI. Una serie di linee equidistanti (i gradini di una scala) non è un muro.
6. **Linee di quota.** La linea su cui sta scritto un valore, anche se spezzata o interrotta dal numero, va su QUOTE.
7. **Linee ridisegnate.** Le linee non sono il ricalco dell'inchiostro: quelle quasi orizzontali o verticali vengono raddrizzate, i pezzi di una stessa linea uniti, le linee che devono coincidere portate sulla stessa coordinata, e i muri prolungati o accorciati fino a incontrarsi negli angoli e negli incroci. Ogni linea che finisce vicino a un'altra la tocca esattamente; frammenti, riccioli della penna e smussi negli angoli vengono tolti. Il risultato sono solo linee, nessuna polilinea. I muri poco fuori misura vengono portati agli spessori scritti sulla tavola (o a 10, 15, 20, 30, 40, 50 cm), spostando la faccia che nessuna quota tiene ferma. I muri fino a 15 cm vanno sul layer «Muri sottili», i gradini su «SCALE».
8. **Lettura dei valori (OCR).** Ogni parola trovata viene letta, anche se scritta in verticale. I valori come "m.4,30" diventano testi sul layer QUOTE e quote vere: danno la scala (anche di una fotocopia ridotta) e le misure a cui adattare il disegno. Ogni valore misura il tratto della sua linea lungo quanto dice (fra i trattini, le linee di richiamo o le facce dei muri che la catena attraversa). Una quota che non torna viene riletta negli altri modi in cui la lettura può aver sbagliato, e si prende la lettura che torna con il disegno o con la somma della sua catena. Su un foglio con valori in metri ("m."), i numeri senza "m" sono centimetri (gli spessori dei muri). Anche le altre parole lette diventano testi modificabili sul layer TESTI, corrette con un vocabolario edilizio ("ba9n0" diventa "bagno"); restano disegnate a linee solo quelle non lette o senza senso (gli scarabocchi di una firma). Il modello di lettura è [`models/text-recognition.onnx`](models/LICENSE.md); senza, le scansioni si convertono lo stesso ma i numeri non si leggono.
9. **Risoluzione.** I dpi sono letti dal file (o, nei PDF, dalla dimensione dell'immagine sulla pagina); altrimenti si presume 300 dpi. Si possono indicare con `--dpi`.

Limiti di oggi per le scansioni: qualche numero viene letto male (un trattino di quota preso per un "1") e qualche tratto di quota è delimitato male: queste quote finiscono su QUOTE_DA_VERIFICARE; gli archi escono come tanti segmenti; nei prospetti e nelle planimetrie anche altre coppie di linee parallele finiscono su MURI; una scritta che tocca una linea (una sottolineatura) resta disegno; niente correzione della prospettiva delle foto.

Limite di oggi: l'adattamento vale per tutto il foglio. Una quota orizzontale sposta le stesse X in tutta la pianta. Le quote oblique vengono solo controllate.

Quando qualcosa non si può leggere lo dice. Per esempio: tutte le linee hanno lo stesso spessore, i testi sono disegnati a linee, oppure il PDF è una scansione.

## Programma dei lavori

1. ✅ **PDF vettoriale → DXF** con layer MURI, QUOTE, TESTI e ALTRO; pagina web, riga di comando e plugin.
   ✅ Spessori e colori delle penne, retini su un layer apposito.
2. ✅ **Misure dalle quote**: scala e unità ricavate dai valori, geometria adattata perché ogni quota misuri il suo valore, elenco delle quote che si contraddicono.
3. **Scansioni e foto** (JPG, PNG, TIFF, PDF scansionati): ✅ raddrizzamento, linee a qualsiasi angolo, scritte separate dal disegno, muri a due linee, linee di quota, lettura dei valori (OCR); da fare gli archi.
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
node scripts/build-single.mjs          # dist/plan2dxf.html: il programma in un solo file
cd plugin; cargo build --release       # plugin per Open CAD Studio
```

Il plugin è compilato per **Open CAD Studio v2026.52 (Plugin API 81)**. Per
un'altra versione del CAD si aggiornano `rev` in `plugin/Cargo.toml` e
`api_version` in `plugin/plugin.toml`.

## Addestramento

Il plugin impara dai tuoi disegni corretti. Apri in Open CAD Studio il disegno che hai corretto o ridisegnato a partire da una scansione, premi **Impara** e scegli la scansione (e il foglio). Il plugin ritrova le piante nel tuo disegno, le sovrappone alle sue e impara:

- i nomi dei tuoi layer e l'unità (metri o millimetri);
- gli spessori dei tuoi muri;
- linea per linea, su quale layer metti le linee che riconosce e quali togli (un piccolo modello «dei vicini più simili»).

Quanto imparato sta nel file `profilo.txt` nella cartella del plugin, sul tuo computer; ogni disegno in più lo arricchisce. Le importazioni successive lo usano; **Dimentica** lo cancella. Dalla riga di comando si usa con `--profilo profilo.txt`.

## Licenza

[GPL-3.0-only](LICENSE). Le licenze delle librerie incluse sono in
`THIRD_PARTY_LICENSES.txt`, allegato a ogni release.

Il modello per la lettura delle scritte (`models/text-recognition.onnx`) è di [ocrs](https://github.com/robertknight/ocrs-models), addestrato sul dataset HierText di Google Research, con licenza CC BY-SA 4.0: vedi [models/LICENSE.md](models/LICENSE.md).
