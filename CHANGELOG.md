# Novità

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
