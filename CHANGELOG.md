# Novità

## [Non rilasciato]

- Il plugin separato per Open CAD Studio non c'è più in questo progetto: Plan2DXF è una scheda del plugin PDF Tools (dalla 0.4.0), che include questo motore. Le release già pubblicate restano. Pagina web, riga di comando e comando per ProgeCAD e IntelliCAD non cambiano.

## [0.12.4]

- Plugin compilato per Open CAD Studio v2026.52 (Plugin API 81): con le versioni precedenti questa versione non si carica. Nessun cambiamento nelle funzioni.

## [0.12.3]

- Release: il plugin.toml pubblicato riporta anche rustc_version, acadrust_source e wire_schema della compilazione, come chiede il Plugin Manager di Open CAD Studio; nella release ci sono anche il programma in un file (plan2dxf.html) e il comando per ProgeCAD e IntelliCAD (plan2dxf.lsp).

## [0.12.2]

- Scansioni, prospetti: le falde del tetto escono intere e dritte (i pezzi di una linea obliqua sono riuniti nella retta che passa per tutti); i tratti spessi in obliquo e i nodi d'inchiostro di pochi mm² non diventano più riempimenti pieni; i trattini di un retino non vengono più presi per lettere di una parola, quindi le linee vicine non finiscono più sul layer QUOTE; i pezzi lunghi di una stessa linea si uniscono anche con vuoti fino a 3 mm.

## [0.12.1]

- Il programma usa il profilo imparato dal plugin (profilo.txt, comando Impara): stessi layer, spessori e scelte delle linee del plugin per Open CAD Studio. Si carica una volta al passo 1 e il browser lo ricorda.

## [0.12.0]

- Programma Plan2DXF in quattro passi (pagina web e file unico `plan2dxf.html`, anche senza internet): apri, parte da ricalcare, quote proposte da confermare una per una (valore da correggere, estremi da trascinare, misura di controllo alla scala delle altre, catene che non tornano segnalate, quote aggiunte a mano, lavoro salvato e ripreso), risultato a confronto con l'originale ed esportazione.
- Motore diviso in due fasi: lettura del foglio con le quote proposte, poi completamento con le quote confermate.
- File `.p2d` e comando P2DXF (`cad/plan2dxf.lsp`) per ProgeCAD e CMS IntelliCAD: linee e testi sui loro layer, quote fatte dal CAD con lo stile di quota corrente. P2DXF_APRI apre il programma.
- Riga di comando: `-o disegno.p2d` scrive il file per ProgeCAD e IntelliCAD.

## [0.11.0]

- Scansioni: gli spessori dei muri scritti in centimetri dentro il muro (10, 15, 40), accanto alla linea di quota interrotta, diventano quote della catena; un valore letto male («17», «47», «110») viene corretto con la misura tra le facce del muro.
- Una quota si aggancia alla faccia lunga dell'edificio piuttosto che a un gradino o a un pianerottolo vicino; dopo la correzione degli spessori le quote tornano sulle facce dei muri.
- Le catene di quote la cui somma non torna col totale vengono segnalate nelle note e il totale va sul layer QUOTE_DA_VERIFICARE.
- Plugin: Impara legge lo stile delle quote del disegno corretto (per esempio HAWKE) e le importazioni lo usano, ricreandolo se il disegno non lo ha.
- Plugin: tutte le quote lette diventano quote del CAD; i tratti, i trattini e i valori della scansione non vengono più inseriti. Le quote che non tornano stanno sul layer QUOTE_DA_VERIFICARE e mostrano la misura del disegno con il valore scritto, per esempio «4,59 (scritto 1,40)».

## [0.10.2]

- Scansioni: le estremità delle quote vengono portate sulla faccia del muro a cui si riferiscono, così il muro misura esattamente quanto dice la quota (prima a mano mancavano 1–2 mm sulla carta, 10–20 cm reali).
- Gli angoli dei muri tagliati di sbieco dalla scansione vengono rifatti a squadra.
- Le facce esterne dei muri rimaste su ALTRO o su QUOTE tornano su MURI.

## [0.10.1]

- Scansioni: le testate dei muri alle aperture vengono allineate e chiuse con la loro linea, come in un disegno CAD.
- Quanto imparato non toglie mai una linea che ne unisce altre due (una testata, uno stipite).
- Plugin: una quota che il disegno non riesce a far tornare resta solo come testo rosso da verificare, non diventa una quota del CAD con un'altra misura.
- Plugin: Impara dice quando comincia e quando ha finito.

## [0.10.0]

- Addestramento: il comando **Impara** (`P2D_IMPARA`) confronta il disegno aperto, corretto o ridisegnato da te, con il foglio da cui è stato fatto. Le piante vengono ritrovate e sovrapposte; il plugin impara i tuoi nomi dei layer, la tua unità, gli spessori dei tuoi muri e, linea per linea, su quale layer metti le linee che riconosce e quali togli. Tutto resta sul computer, nel file `profilo.txt` accanto al plugin; le importazioni successive lo usano. **Dimentica** (`P2D_DIMENTICA`) lo cancella. Riga di comando: `--profilo`.
- Spessori dei muri presi dai valori scritti sulla tavola (multipli di 5 cm), altrimenti 10, 15, 20, 30, 40, 50, 60 cm.
- Nuovi layer: «Muri sottili» (muri fino a 15 cm) e «SCALE» (i gradini).
- Disegno in metri: predefinito nel plugin, `--metri` dalla riga di comando.
- Plugin: le quote diventano quote del CAD (stile PLAN2DXF, trattini obliqui, valore in metri con la virgola) al posto di linee e testi.

## [0.9.0]

- Scansioni, controlli "da geometra": una quota che non torna con il disegno viene riletta negli altri modi in cui la lettura può aver sbagliato (un "1" che è il trattino della quota, cifre che si somigliano, virgola fuori posto). Si prende la lettura che torna con il disegno o che fa tornare la catena di quote con il suo totale. Le quote rilette sono elencate nelle note.
- Scansioni: i muri poco più spessi o sottili di quelli consueti (12, 25, 30, 40 cm…) vengono portati allo spessore consueto, spostando la faccia che nessuna quota tiene ferma.

## [0.8.0]

- Scansioni: molto meno rumore. Tolti i frammenti isolati, i riccioli della penna e gli smussi negli angoli dei muri; i pezzi di un muro rimasti su ALTRO uniti al muro; ogni linea che finisce vicino a un'altra la tocca esattamente (solo linee, nessuna polilinea).
- Scansioni: ogni quota misura il tratto che il suo valore indica. Dalle quote in metri si ricava la scala, poi per ogni valore si sceglie, fra i segni della linea di quota e le facce dei muri che attraversa, il tratto lungo quanto il valore; così anche le catene interne alla casa vengono rispettate. Un "1" letto al posto del trattino della quota viene riconosciuto ("11,40" è "1,40").
- Lo stesso file dà sempre lo stesso disegno.

## [0.7.0]

- Plugin: per un PDF di più fogli una finestra chiede quale foglio importare, oppure tutti (messi uno accanto all'altro).
- Scansioni: le linee vengono ridisegnate invece che ricalcate: raddrizzate, unite, allineate sulla stessa coordinata, con gli angoli e gli incroci dei muri chiusi.
- Scansioni: tutte le scritte lette diventano testi modificabili sul layer TESTI, non solo i valori delle quote; le parole lette quasi giuste vengono corrette con un vocabolario edilizio (bagno, soggiorno, pranzo…).
- Scansioni: un valore scritto di traverso in un'interruzione larga della sua linea ("m 9,20" a mano) ora diventa una quota.
- Scansioni: una linea di quota disegnata a mano in più pezzi non perfettamente allineati viene presa intera; i riccioli della penna alle estremità non sono più presi per trattini.
- Scansioni: su un foglio in metri un numero con i decimali è in metri anche se la "m" non è stata letta; i numeri che darebbero una scala impossibile (fuori da 1:20 – 1:5000) restano scritte sul layer TESTI invece di finire su QUOTE.

## [0.6.0]

Lettura dei valori delle quote nelle scansioni (OCR).

- Ogni parola trovata nella scansione viene letta con il modello di riconoscimento di ocrs, anche se scritta in verticale.
- I valori letti ("m.4,30", "40"…) diventano testi sul layer QUOTE e quote vere: danno la scala del disegno (anche di una fotocopia ridotta) e le misure a cui adattarlo. Quelle che non tornano vanno su QUOTE_DA_VERIFICARE.
- Il modello (`models/text-recognition.onnx`, CC BY-SA 4.0) viene caricato all'avvio: dalla riga di comando (opzione `--modello`, o cercato nella cartella `models`), dal plugin (installato accanto a esso) e dalla pagina web (scaricato la prima volta).

## [0.5.0]

Scansioni molto più pulite.

- Le linee si ricavano seguendo l'asse di ogni tratto: escono dritte a qualsiasi angolo (strade oblique, falde dei tetti), non più a scalini.
- Le scritte vengono riconosciute (lettere vicine della stessa altezza, anche scritte in verticale) e messe sul layer TESTI così come sono disegnate, invece di diventare rettangolini sui muri.
- Timbri e marche da bollo vengono lasciati fuori.
- Muri disegnati a due linee (disegni a mano, scansioni): riconosciuti come coppie di linee parallele a distanza di spessore di muro; le serie di linee equidistanti (gradini) non sono muri.
- Le linee su cui sta scritto un valore vanno sul layer QUOTE, anche se spezzate o interrotte dal numero (i numeri non si leggono ancora).

## [0.4.0]

Spessori, colori e retini.

- Ogni linea conserva lo spessore della sua penna (arrotondato agli spessori standard dei CAD) e il suo colore.
- Nuovo layer **RETINI**: le campiture colorate diventano retini pieni (HATCH) con il loro colore e i loro fori; i motivi a tratteggio (tegole, mattoni, puntinati…) vanno su RETINI come linee.
- Le campiture nere o grigie restano sezioni di muro, su MURI, ora anche come retino pieno.
- Il DXF passa dalla versione R12 alla R2000 (AC1015), necessaria per spessori, colori RGB e retini; viene verificato rileggendolo con la libreria DXF usata da Open CAD Studio.
- Pagina web: anteprima con i colori e gli spessori del disegno, oppure con i colori dei layer.
- Plugin: linee con spessore e colore, retini pieni sul layer RETINI.

## [0.3.0]

Scansioni e fotocopie.

- Si aprono JPG, PNG, TIFF e PDF scansionati (immagini JPEG, compresse o fax CCITT bianco e nero, anche ruotate sulla pagina).
- Inchiostro distinto dalla carta in base alla carta intorno: le fotocopie con ombre o più grigie da un lato si leggono.
- Foglio raddrizzato automaticamente (fino a ±15°).
- Linee orizzontali e verticali con il loro spessore; tratti spessi (sezioni campite) sul layer MURI. I gradini lungo i bordi raddrizzati non diventano linee.
- Risoluzione letta dal file (PNG, JPEG, TIFF, posizione nel PDF), oppure `--dpi` e il campo «Scansione a … dpi» nella pagina web.
- Le quote delle scansioni non si leggono ancora: la scala va indicata.

## [0.2.0]

Il disegno a grandezza reale, seguendo i valori delle quote.

- Scala e unità (m, cm, mm) ricavate dai valori delle quote; si possono anche indicare.
- Il disegno viene adattato alle quote orizzontali e verticali con i minimi quadrati: esatto se le quote sono coerenti, altrimenti la differenza viene distribuita.
- Le quote che non tornano finiscono sul layer QUOTE_DA_VERIFICARE e vengono elencate, con la misura che risulta dal disegno.
- Quote in catena su una sola linea: ogni valore prende il suo tratto tra i trattini. La linea di quota disegnata oltre i trattini non falsa più la misura.
- Riga di comando: `--unita`, `--solo-scala`; la scala, se non indicata, viene ricavata.
- Pagina web: scala automatica, scelta dell'unità, «Adatta il disegno alle quote», quote da verificare cerchiate in rosso.
- Plugin: scala ricavata dalle quote di predefinito (`P2D_SCALA AUTO`), quote da verificare elencate nella riga di comando.

## [0.1.0]

Prima versione di test.

- PDF vettoriale → DXF: linee, archi e testi, con layer MURI, QUOTE, TESTI e ALTRO.
- Muri: la penna più pesante del foglio e le campiture piene delle sezioni.
- Quote: numero, linea di quota, trattini o frecce e linee di richiamo; il valore viene letto.
- Scala del disegno: il DXF è in millimetri reali.
- Tre modi d'uso con lo stesso motore: pagina web (tutto nel browser), riga di comando `plan2dxf`, plugin per Open CAD Studio v2026.51 (scheda Plan2DXF: *Importa disegno*, *Scala*).
