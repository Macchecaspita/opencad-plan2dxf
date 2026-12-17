;;; SPDX-License-Identifier: GPL-3.0-only
;;; Plan2DXF per ProgeCAD, CMS IntelliCAD (e AutoCAD con AutoLISP).
;;;
;;; Comandi:
;;;   P2DXF        inserisce nel disegno aperto un file .p2d preparato da
;;;                Plan2DXF (pagina web o riga di comando): linee e testi sui
;;;                loro layer, le quote disegnate dal CAD con lo stile di
;;;                quota corrente (per esempio HAWKE).
;;;   P2DXF_APRI   apre il programma Plan2DXF (plan2dxf.html) nel browser,
;;;                per leggere una scansione e confermare le quote.
;;;
;;; Per caricarlo: comando APPLOAD, scegli questo file (e, se vuoi, mettilo
;;; tra i file caricati all'avvio perché si carichi ogni volta).

(defun p2d:split (s sep / out field i c)
  ;; The fields of a line split by the character SEP (plain AutoLISP, for
  ;; every CAD that reads it).
  (setq out '() field "" i 1)
  (while (<= i (strlen s))
    (setq c (substr s i 1))
    (if (= c sep)
      (setq out (cons field out) field "")
      (setq field (strcat field c)))
    (setq i (1+ i)))
  (reverse (cons field out)))

(defun p2d:pt (x y)
  ;; A point of the file, scaled and moved to where the user put it.
  (list (+ (car p2d:base) (* p2d:k (atof x)))
        (+ (cadr p2d:base) (* p2d:k (atof y)))
        0.0))

(defun p2d:layer (name aci)
  ;; The layer, made if the drawing has not got it (the user's stays as it is).
  (if (not (tblsearch "LAYER" name))
    (entmake (list '(0 . "LAYER") '(100 . "AcDbSymbolTableRecord")
                   '(100 . "AcDbLayerTableRecord") (cons 2 name) '(70 . 0)
                   (cons 62 aci) '(6 . "Continuous")))))

(defun c:P2DXF (/ file f line w kind units ins old n-lines n-texts n-dims
                  p1 p2 how text oldlayer olderr)
  (setq file (getfiled "Plan2DXF: scegli il file .p2d" "" "p2d" 0))
  (if (not file) (progn (princ "\nNessun file scelto.") (exit)))
  (setq f (open file "r"))
  (if (not (and f (setq line (read-line f)) (wcmatch line "P2D*")))
    (progn (if f (close f)) (princ "\nNon e' un file di Plan2DXF.") (exit)))
  ;; Where, and at what size: the drawing in metres or millimetres as the
  ;; file says, brought to the units of this drawing (INSUNITS 4 mm, 6 m).
  (setq p2d:base (getpoint "\nPunto di inserimento <0,0>: "))
  (if (not p2d:base) (setq p2d:base '(0.0 0.0 0.0)))
  (setq p2d:k 1.0
        ins (getvar "INSUNITS"))
  (setq old (list (getvar "OSMODE") (getvar "CMDECHO") (getvar "CLAYER"))
        olderr *error*)
  (defun *error* (msg)
    (setvar "OSMODE" (nth 0 old)) (setvar "CMDECHO" (nth 1 old)) (setvar "CLAYER" (nth 2 old))
    (setq *error* olderr)
    (if (not (wcmatch (strcase msg) "*CANCEL*,*ANNULL*,*QUIT*")) (princ (strcat "\nPlan2DXF: " msg)))
    (princ))
  (setvar "OSMODE" 0)
  (setvar "CMDECHO" 0)
  (command "_.UNDO" "_BEGIN")
  (setq n-lines 0 n-texts 0 n-dims 0)
  (while (setq line (read-line f))
    (setq w (p2d:split line (chr 9))
          kind (car w))
    (cond
      ((= kind "UNITA")
       (setq units (cadr w))
       (cond ((and (= units "m") (= ins 4)) (setq p2d:k 1000.0))
             ((and (= units "mm") (= ins 6)) (setq p2d:k 0.001))))
      ((= kind "LAYER") (p2d:layer (nth 1 w) (atoi (nth 2 w))))
      ((= kind "LINE")
       (entmake (list '(0 . "LINE") (cons 8 (nth 1 w))
                      (cons 10 (p2d:pt (nth 2 w) (nth 3 w)))
                      (cons 11 (p2d:pt (nth 4 w) (nth 5 w)))
                      (cons 370 (atoi (nth 6 w)))))
       (setq n-lines (1+ n-lines)))
      ((= kind "TEXT")
       (entmake (list '(0 . "TEXT") (cons 8 (nth 1 w))
                      (cons 10 (p2d:pt (nth 2 w) (nth 3 w)))
                      (cons 40 (* p2d:k (atof (nth 4 w))))
                      (cons 50 (* pi (/ (atof (nth 5 w)) 180.0)))
                      (cons 1 (nth 6 w))))
       (setq n-texts (1+ n-texts)))
      ((= kind "QUOTA")
       ;; Made by the CAD, with the current dimension style.
       (setvar "CLAYER" (nth 1 w))
       (setq p1 (p2d:pt (nth 2 w) (nth 3 w))
             p2 (p2d:pt (nth 4 w) (nth 5 w))
             how (nth 6 w)
             text (if (> (length w) 7) (nth 7 w) ""))
       (cond
         ((= how "A")
          (if (= text "")
            (command "_.DIMALIGNED" p1 p2 p1)
            (command "_.DIMALIGNED" p1 p2 "_T" text p1)))
         (T
          (if (= text "")
            (command "_.DIMLINEAR" p1 p2 (if (= how "H") "_H" "_V") p1)
            (command "_.DIMLINEAR" p1 p2 "_T" text (if (= how "H") "_H" "_V") p1))))
       (setq n-dims (1+ n-dims)))))
  (close f)
  (command "_.UNDO" "_END")
  (setvar "OSMODE" (nth 0 old))
  (setvar "CMDECHO" (nth 1 old))
  (setvar "CLAYER" (nth 2 old))
  (setq *error* olderr)
  (princ (strcat "\nPlan2DXF: " (itoa n-lines) " linee, " (itoa n-texts) " testi, "
                 (itoa n-dims) " quote (stile " (getvar "DIMSTYLE") ")."
                 (if (/= p2d:k 1.0) (strcat " Scalato di " (rtos p2d:k 2 3) " per le unita' del disegno.") "")))
  (princ))

(defun c:P2DXF_APRI (/ html)
  ;; The program, next to this file or in the support paths.
  (setq html (findfile "plan2dxf.html"))
  (if html
    (startapp "explorer.exe" (strcat "\"" html "\""))
    (princ "\nNon trovo plan2dxf.html: mettilo nella stessa cartella di plan2dxf.lsp, o in un percorso di supporto."))
  (princ))

(princ "\nPlan2DXF caricato: P2DXF inserisce un file .p2d, P2DXF_APRI apre il programma.")
(princ)
