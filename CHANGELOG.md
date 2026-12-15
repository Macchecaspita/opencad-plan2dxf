# Novità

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
