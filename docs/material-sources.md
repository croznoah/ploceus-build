# Where the material numbers come from

The numbers in `crates/ploceus-sim/src/stock.rs` and the limits in `crates/ploceus-eval/src/making/rules.rs`, with the pages they were read from and where those pages disagree. Collected in December 2026. Marks: `[s]` or `(S)` was seen only in a search result, `[c]` or `[chart]` was read off a printed graph, `[d]` or `(D)` was worked out from the source's figures, `nf` was not found.

The table is not a copy of this: where sources differ it takes the lower strength, and each row's `sources` says which one it follows. Photopolymer resin is Formlabs' Clear Resin V5 data sheet, cured for 15 minutes at 60 °C.

## Aluminium, steel and stainless steel

Conventions
- YS/UTS/A are written "min / typ": the standard's minimum, then the typical value.
- "[s]" means I saw the figure only as text in a search result, not on an opened page.
- "[chart]" means I read it off a printed graph, about ±3%.
- "nf" means not found.
- Fatigue is fully reversed (R=-1) unless stated.
- T is the temperature up to which strength is about as at room temperature. The basis is given in the source line. Most sources give no such number directly.
- Bend is the minimum inside radius ÷ thickness, 90° cold, about 1–3 mm.

| Material | ρ g/cm3 | E GPa | ν | YS MPa | UTS MPa | A % | k W/mK | c J/kgK | CTE 1e-6/K | Fatigue MPa @ cycles | T °C | Bend ×t |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 6061-T6 | 2.70 | 68.9 | 0.33 | 241 / 276 | 290 / 310 | 4–10 / 12 | 167 | 896 | 23.6 | 97 @5e8 RRM | 80 (90% YS at ~105 [chart]) | 1.5 (1.6 mm), 2.5 (3.2 mm) |
| 6063-T5 | 2.70 | 68.9 | 0.33 | 110 / 145 | 152 / 186 | 8 / 12 | 209 | 900 | 23.4 | 69 @5e8 RRM | 80 | – |
| 6082-T6 (extruded, ≤5 mm) | 2.71 | 70 | 0.33 | 250 / 240–260 (plate) | 290 / 295–310 (plate) | 8 / 7–10 | 172 | 897 | 23.1 | 103 @1e9 axial, ultrasonic (see flags) | 80 (EC9: 90% YS at 100) | 2.5 (0.4–1.5 mm); T651 3.5 (1.5–3 mm) |
| 5052-H32 | 2.68 | 70.3 | 0.33 | 152 / 193 | 214 / 228 | 4–9 / 12 | 138 | 880 | 23.8 | 117 @5e8 RRM | 80 (H34: ~100% YS at 93 [chart]) | 1 (1.6 mm), 1.5 (3.2 mm) |
| 7075-T6 | 2.81 | 71.7 | 0.33 | 462 / 503 | 524 / 572 | 7 / 11 | 130 | 960 | 23.6 | 159 @5e8 RRM | 80 (~90% YS at 93, falls fast above on long exposure [chart]) | 5 (1.6 mm), 6 (3.2 mm) |
| 2024-T3 | 2.78 | 73.1 | 0.33 | 290 / 345 | 441 / 483 | 10–15 / 18 | 121 | 875 | 23.2 | 138 @5e8 RRM | 80 (~90% YS at 121 [chart]) | 4 (1.6 mm), 5 (3.2 mm) |
| A356-T6 cast (sand typ; min = AMS 4218 T6P) | 2.67 | 72.4 | 0.33 | 152 / 165 | 221 / 234 | 2 / 3.5 | 152 | 963 | 21.5 | 90 @5e8 RRM [s] | nf for castings | – |
| A380 die cast (typ only) | 2.71 [s] | 71 | 0.33 [s] | 159 | 324 | 3.5 [s] | 96 [s] | 963 | 21.8 [s] | 138 @5e8 RRM | nf for castings | – |
| S235JR | 7.85 | 210 | nf for grade; 0.3 used for S275/S355 | 235 min | 360–510 min range | 17–21 min (A80, 1–3 mm), 26 (≥3 mm) | 54 | 461 | 11.1 | 202 @1e7 axial (S235JRC+C, cold drawn, Rm 534) | nf (design YS 187 at 100) | 1 (up to 1.6 at thin end of a band) |
| S355JR | 7.85 | 210 | 0.3 | 355 min | 510–680 (<3 mm), 470–630 (≥3 mm) | 14–18 min (<3 mm), 22 (≥3 mm) | 54 | 461 | 11.5 | 240 @2e7 axial | nf (design YS 254 at 100) | 1.7 |
| 1018 cold drawn (typ) | 7.87 | 200 | 0.29 | 370 | 440 | 15 | 51.9 | 486 (at ≥100 °C) | 12.0 | nf. Nearest: C15E+C cold drawn 251 @1e7 axial, Rm 598 | nf; long exposure at 149–371 embrittles many carbon steels | nf for 1018. A36 plate: 1.5 |
| 1045 cold drawn (min, 16–38 mm) | nf | 200 | 0.29 | 510 / 517 | 650 / 627 | 8 / 16 | 44.9 | 486 (at 100 °C) | 12.5 | 319 staircase, rotating bending (bar with YS 500–520, Rm 690–710; condition not named) | nf; as 1018 | – |
| 4140 Q&T pre-hard, 269–331 HB, tempered 540–680 °C | 7.85 | 210 | 0.29 | 740 min | 930–1080 | 12 min | 42.6 | 470 | 11.1–12.1 | 520 rotating/bending at Rm 1130 (cycles not stated) | ~150 (~90% YS [chart, ½ h, all low-alloy steels]) | – |
| Spring strip AISI 1095 (Alleima 20C), hardened and tempered, 1.0–3.5 mm | 7.85 | 210 (from Ck75) | 0.29 (from Ck75) | 1450 nominal | 1600 nominal | nf | 49 | 461 (C75S, 20 °C) | 10.4 | nf | 120 (vendor limit for 1074/1075) | nf (a table exists, values not readable) |
| Spring strip AISI 1075 (C75S+QT) | 7.85 | 210 | 0.29 | >90% of UTS [s] | 1200–1900 range | nf | 52 | 461 | 11 | nf | 120 | nf |
| DX51D+Z | 7.67–7.86 [s] | 190–210 [s] | 0.27–0.30 [s] | none guaranteed in mill sheets; 140 min in one database [s] | 270–500 | 22 min (A80, 0.7–6 mm) | nf | nf | nf | nf | 200 (zinc-coating limit) | 2 [s, Magnelis coated steel, not plain +Z] |
| 304 annealed | 8.00 | 193 | 0.29 | 205 / 215–290 | 515 / 505–655 | 40 / 55–70 | 16.2 | 500 | 17.0 | 241 (cycles not stated) | YS not held: 210→157 at 100. Avoid continuous 425–860 | 0.5 above 0.8 mm |
| 316 annealed | 8.00 | 193 | 0.30 | 205 / 290 | 515 / 580–627 | 40 / 50–55 | 16.3 | 500 | 16.0 | 207 [s], cycles nf; "~35% of UTS @1e7" | YS not held: 220→177 at 100 | 0.5 above 0.8 mm |
| 17-4 PH H900 | 7.80 | 197 | 0.272 | 1172 / 1275 | 1310 / 1379 | 5 / 9 | 17.8 | 460 | 10.8 | 655 @~1e7–4e7 rotating | 316 (mill claim; see flags) | – |
| 430 annealed | 7.70 | 200 | 0.28–0.30 | 205 / 310 | 450 / 483 | 22 (>1.2 mm), 20 (≤1.2 mm) / 28 | 23.9–26.1 | 460 | 10.4 | 179 [s], cycles nf; "35–45% of UTS @1e7" (≈169–217) | YS 280→220 at 100. Toughness falls above ~340 | 0.5 above 0.8 mm |

**Sources**

Shared:
- MIL-HDBK-5J: https://everyspec.com/MIL-HDBK/MIL-HDBK-0001-0099/MIL_HDBK_5J_139/
- United Aluminum bend table: https://unitedaluminum.com/?p=859
- Aircraft Spruce, specified minima and bend radii: https://www.aircraftspruce.com/pdf/2026Individual/Cat26041.pdf
- EN 485-2 bends via Color Metal: https://color-metal.ro/en/determining-minimum-bending-radius
- Aluminium 80 °C: EN 1999-1-1 cl. 3.2.2 (reduce strength for service from 80–100 °C), seen only [s] at https://eng-tips.com/threads/en-1999-service-temperature-versus-design-temperatures.496161
- Outokumpu Steel Grades, hot yield of stainless (EN minimum): https://www.outokumpu.com/-/media/from-sharepoint/documents/product/outokumpu-steel-grades-properties-global-standards.pdf

Per material:
- 6061-T6:
  - ASM/AA sheet: https://quickparts.com/wp-content/uploads/2024/05/Aluminum-6061.pdf
  - Minimum: MIL-HDBK-5J Table 3.6.2.0(b1), A basis, LT
  - Hot yield: Fig 3.6.2.2.1(b)
  - Bend: United Aluminum
- 6063-T5:
  - ASM: https://www.aerospacemetals.com/wp-content/uploads/2023/06/Aluminum-6063-T5.pdf
  - Minimum, Aluminum Association Table 11.1: https://www.aluminum.org/sites/default/files/2022-12/Table_11.1.pdf
- 6082-T6:
  - Hydro (EN 755-2 minimum, physical properties): https://hydro.com/globalassets/08-about-hydro/hydro-worldwide/austria/nenzing/alloy-data-sheets/hydro-en-aw-6082.pdf
  - Typical plate values: Gleich EN AW-6082 sheet, 03.05.2024 (URL not kept)
  - ν (author's "accepted value for Al alloys") and fatigue, Metals 2025 15(2):127: https://mdpi.com/2075-4701/15/2/127
  - Hot yield against EC9: https://eprints.whiterose.ac.uk/114499/3/metals-07-00126.pdf
  - Bend: Color Metal
- 5052-H32:
  - ASM: https://www.aerospacemetals.com/wp-content/uploads/2023/06/Aluminum-5052-H32.pdf
  - Minimum: MIL-HDBK-5J Table 3.5.1.0(b1); elongation from Spruce
  - Hot yield: Fig 3.5.1.3.1(b), H34 temper
  - Bend: United Aluminum
- 7075-T6:
  - ASM: https://quickparts.com/wp-content/uploads/2024/05/Aluminum-7075.pdf
  - Minimum: MIL-HDBK-5J Table 3.7.6.0(b1), 0.3–1.0 mm sheet, LT
  - Hot yield: Fig 3.7.6.1.1(d)
  - Bend: United Aluminum
- 2024-T3:
  - ASM: https://www.aerospacemetals.com/wp-content/uploads/2023/06/Aluminum-2024-T3.pdf
  - Minimum: MIL-HDBK-5J Table 3.2.3.0(b1), LT; elongation from Spruce
  - Hot yield: Fig 3.2.3.1.1(b)
  - Bend: United Aluminum
- A356-T6:
  - MatWeb values quoted at https://www.finishing.com/309/92.shtml
  - Minimum, k and c: MIL-HDBK-5J Table 3.9.5.0(c)
  - CTE, Xometry: https://xometry.asia/wp-content/uploads/2025/07/1774070994-A356-Datasheet.pdf
  - Fatigue [s]: https://matmatch.com/materials/mitf205-aa-356-0-t6
- A380:
  - Dynacast/NADCA [s]: https://www.dynacast.com/en-gb/resources/material-information/die-cast-metal-properties
  - E and c, Xometry: https://xometry.asia/wp-content/uploads/2021/12/1773641044-A380-Datasheet.pdf
  - Fatigue, OSTI 751030: https://www.osti.gov/servlets/purl/751030
  - ν [s]: makeitfrom.com
- S235JR:
  - thyssenkrupp S235Jxx 11/2016 (EN 10025-2; AD 2000 W1 hot values): https://ucpcdn.thyssenkrupp.com/_legacy/UCPthyssenkruppBAMXFrance/assets.files/product_pdf/carbon_flat_steel_/plates_and_slabs_carbon_steel/s235jr_1_0038_11_2016_engl.pdf (bend is for the JRC flanging grade)
  - Fatigue, Materials 2023 16(2):884: https://pmc.ncbi.nlm.nih.gov/articles/PMC9863500
- S355JR:
  - thyssenkrupp S355Jxx 01/2017: https://d2zo35mdb530wx.cloudfront.net/_binary/UCPthyssenkruppBAMaterialsSchulte/b77b3b4b-6b63-4ad2-9832-7e1d9890a9c4/Werkstoffdatenblatt-S355Jxx.pdf
  - Fatigue and ν, Gorash et al., Strain 2025: https://strathprints.strath.ac.uk/92334/1/Gorash-etal-Strain-2025-Comparative-fatigue-analysis-of-structural-steels.pdf
  - Bend, Kalmar quoting EN 10025-2 (J0C/J2C flanging grades): https://www.kalmarglobal.com/492a7a/globalassets/media/262824/262824_11010.0002---Hot-rolled-non-alloy-structural-steels.pdf
- 1018:
  - MatWeb: https://quickparts.com/wp-content/uploads/2024/05/Steel-1018.pdf
  - CTE, Abrams: https://files.abrams-industries.com/steel/en_us/1018-A36.pdf
  - C15E+C fatigue: PMC9863500, as above
  - Embrittlement range: MIL-HDBK-5J §2.2
  - A36 bend, AISI RP98-1 (bend line across rolling; ×1.5 if parallel): https://www.buildusingsteel.org/wp-content/uploads/2022/05/AISI-RP98-1-Fabrication-Guidelines-for-Cold-Bending-republished-May-2022.pdf
- 1045:
  - Minimum, voestalpine: https://www.voestalpine.com/highperformancemetals/australia/app/uploads/sites/265/2024/08/Datasheet-1045-2026-v2-1.pdf
  - Typical, Alro: https://www.myalro.com/gradeinfo/Metals_Gridpt.aspx?gp=0004 (that page does not name the condition)
  - k and CTE, Abrams: https://files.abrams-industries.com/steel/en_us/1045.pdf
  - c, Abrams: https://us.abrams-industries.com/steel/tool-steel/1045
  - E and ν, AZoM: https://www.azom.com/article.aspx?ArticleID=6130
  - Fatigue, UPB Sci. Bull.: https://scientificbulletin.upb.ro/static/pdfs/rez59b_850427.pdf
- 4140:
  - voestalpine: https://www.voestalpine.com/highperformancemetals/australia/app/uploads/sites/265/2024/08/Datasheet-4140-2026-v2.pdf
  - E, k, c and fatigue, Swiss Steel 42CrMoS4: https://swisssteel-group.com/content-media/documents/Data-Sheets/Engineering-Steel/42CrMoS4_en.pdf
  - ρ and CTE 12.1, thyssenkrupp 42CrMo4: https://ucpcdn.thyssenkrupp.com/_binary/UCPthyssenkruppBAMaterialsSchulte/dc4e3d67-9afe-4b41-8794-a82c0d3ab7bb/42CrMo4-42CrMoS4-1.7225-1.7227.pdf
  - CTE 11.1, Abrams 4140PH: https://files.abrams-industries.com/steel/en_us/4140PH-4142PH.pdf
  - ν, MatWeb 4140 normalised: https://quickparts.com/wp-content/uploads/2024/05/Steel-4140.pdf
  - Hot yield: MIL-HDBK-5J Fig 2.3.1.1.1
- 1095 strip:
  - Alleima 20C, 2025-05-09: https://alleima.com/en/technical-center/material-datasheets/strip-steel/alleima-20c
  - E and ν, Matthey Ck75: https://www.matthey.ch/fileadmin/user_upload/downloads/fichetechnique/EN/1.1248-Ck75_v22E.pdf
  - c: MFG Robots C75S page (weak source, URL not kept)
  - Temperature, Coiling Technologies: https://www.coilingtech.com/aisi-1074-1075-springs/
- 1075 strip:
  - UTS, Waelzholz (EN 10132): https://www.waelzholz.com/en/steel-materials/hardened-and-tempered-steel-strip/martensite
  - ρ, SIJ Ravne: https://cms.sij.si/storage/153/file7562.pdf
  - E, ν, k and CTE: Matthey Ck75, as above. Its printed c of 50.2 J/kgK is an evident misprint; do not use it.
  - Temperature: Coiling Technologies, as above
- DX51D+Z:
  - ArcelorMittal E20 (EN 10346): https://ssc.arcelormittal.com/IMG/pdf/mc_hot_dip_galvanised_steel_-_e20-2.pdf
  - ρ, E, ν and YS 140 [s], Total Materia: https://www.totalmateria.com/en-us/material/1429854 and /1429605
  - 200 °C, American Galvanizers Association: https://galvanizeit.org/knowledgebase/article/galvanized-steel-s-performance-in-extreme-temperatures
  - Bend [s], ArcelorMittal E35: https://www.scribd.com/document/642194257/E35-EN
- 304:
  - ASTM A240 minimum, Allegheny Ludlum: https://ncsx.pppl.gov/NCSX_Engineering/Materials/StainlessSteel/302_305data.pdf
  - Typical and fatigue, Cleveland-Cliffs: https://d1io3yog0oux5.cloudfront.net/_7ce3a04c09e74bf31ff5f89fc888db25/clevelandcliffs/db/1190/10510/file/CLF_ProductData_304-304LSS_052021.pdf
  - ASM: https://www.aerospacemetals.com/wp-content/uploads/2023/07/AISI-Type-304-Stainless-Steel.pdf
  - Bend, Aperam: https://www.aperam.com/sites/default/files/documents/FT_304_en_web.pdf
  - 425–860 °C: thyssenkrupp UK 304L sheet 11/2017 (URL not kept)
  - CTE 17.0 is my midpoint of 16.9 (Cliffs) and 17.3 (ASM)
- 316:
  - ASTM A240 minimum, Allegheny Ludlum: https://ncsx.pppl.gov/NCSX_Engineering/Materials/StainlessSteel/316_317data.pdf
  - Cleveland-Cliffs: https://d1io3yog0oux5.cloudfront.net/_464c1f648dd1e0c96c45d68cdce1cf31/clevelandcliffs/db/1190/10513/file/CLF_ProductData_316-316LSS_052021.pdf
  - ASM: https://www.aerospacemetals.com/wp-content/uploads/2023/07/AISI-Type-316-Stainless-Steel-annealed-sheet.pdf
  - ν and bend, Aperam 316L: https://www.aperam.com/sites/default/files/documents/FT_316L_en_web.pdf
  - Fatigue [s]: https://www.onlinemetals.com/en/product-guide/alloy/316
- 17-4 PH H900:
  - Cleveland-Cliffs: https://d1io3yog0oux5.cloudfront.net/_7ce3a04c09e74bf31ff5f89fc888db25/clevelandcliffs/db/1190/10503/file/CLF_ProductData_17-4-PHSS_052021.pdf
  - k, ATI: https://www.atimaterials.com/Products/Documents/datasheets/stainless-specialty-steel/precipitationhardening/ati_17-4_tds_en_v2.pdf
  - Fatigue, Boeing 1968 via Waterloo: https://fde.uwaterloo.ca/Fde/Materials/SSteel/17-4_16-4_15-5PH/boeing17-4PH-H900.html
- 430:
  - Typical, Cleveland-Cliffs: https://d1io3yog0oux5.cloudfront.net/_34412d1101278a5826e080d91fd474cb/clevelandcliffs/db/1190/11606/file/CLF_ProductData_FerriticAutoTrim_052021.pdf
  - k 23.9 and fatigue ratio, ATI: https://www.atimaterials.com/Products/Documents/datasheets/stainless-specialty-steel/ferritic/ati_430_tds_en.pdf
  - ASTM A240 minimum, ν 0.30 and 340 °C, Austral Wright: https://www.australwright.com.au/technical-data/alloys/stainless-steel/stainless-steel-grade-430/
  - Bend and ν 0.28, Aperam K30: https://media.hornbach.ro/hb/technicaldatasheet/as.64955535.pdf
  - ASM: https://www.aerospacemetals.com/wp-content/uploads/2023/07/AISI-Type-430-Stainless-Steel-annealed-sheet.pdf
  - Fatigue 179 [s]: onlinemetals.com

**Flags: sources differ by more than 10%**
- Minimum against typical YS:
  - 6061: 241 / 276
  - 6063: 110 / 145
  - 5052: 152 / 193
  - 2024: 290 / 345
  - 304: 205 / 290
  - 316: 205 / 290
  - 430: 205 / 310
- Minimum against typical UTS: 6063 152 / 186; 304 515 / 655; 316 515 / 627.
- 6082:
  - k 172 (Hydro) vs up to 220 (Gleich, 170–220).
  - Fatigue 103 @1e9 (2.5% failure curve) vs 84 endurance asymptote in the same paper. The test was ultrasonic push-pull at 20 kHz. No 5e8 rotating-beam value found.
- Aluminium bends at 1.6 mm:
  - 5052: 1 (United) vs 0 (Spruce)
  - 6061: 1.5 vs 1–2
  - 7075: 5 vs 4–6
  - 2024: 4 vs 3–5 (EN 485-2: 4)
- A356:
  - Fatigue 90 [s] vs 75 [s, makeitfrom, 356.0-T6].
  - Permanent-mould T6 is stronger: YS 207–276, UTS 276–345, A 5–12 (Xometry).
- A380: A 3.5 vs 2.5 (Xometry); k 96 vs 109 (Xometry).
- S235 bend: 1 (EN flanging grade) vs 1.5 (AISI, A36 plate).
- S355:
  - Fatigue 240 (test) vs 200 (Granta).
  - Bend 1.7 vs 1.5 (AISI, A572-50 plate).
- 1018: YS 370 (MatWeb) vs 310–379 (Castle); A 15 vs 16–36.
- 1045:
  - YS 510 (min) vs 585 [s, WinSteel, <20 mm]; A 8 vs 12 [s] vs 16 (Alro).
  - AZoM's 310/565 matches a hot-rolled condition, not cold drawn.
  - Normalised: 300 / 570–700 / 14 (voestalpine).
- 4140 fatigue: 520 (Swiss Steel, at Rm 1130, stronger than this row) vs 414 (weak trade source).
- 1095/1075 strip: strength depends on thickness. Alleima 20C runs from UTS 2100 / YS 1900 below 0.125 mm to 1600 / 1450 at 1 mm and over.
- 304:
  - Typical YS 215 (ASM) vs 290 (Cliffs); UTS 505 vs 655; A 70 vs 55.
  - Bend 0.5 (Aperam) vs 0 (stainless forming guide) vs ~1.5 (American Machine Tools, for 302).
- 316 bend: 0.5 (Aperam) vs 0 (forming guide).
- 17-4 PH temperature: the mill says "good mechanical properties" to 316 °C, but MIL-HDBK-5J Fig 2.6.9.1.2 shows compressive yield at ~71% there and ~94% at 93 °C [chart]. By a strict "about as at room temperature" test, use ~100 °C.
- 430:
  - k 16 (Aperam) vs 23.9 (ATI) vs 26.1 (ASM)
  - c 460 vs 600 (Austral Wright)
  - CTE 13.0 (Aperam) vs 10.1–10.4 (others)
  - Typical YS 310 (Cliffs) vs 345 (ASM)

## Other metals and plastics

KEY: [s] = read only in a search-result extract, page not opened (every makeitfrom.com value is [s], because the site refuses automated access). [c] = my reading of a printed chart. [d] = derived by me from the source's figures or rule. nf = not found. n/a = does not apply. R = load ratio. Values are typical unless marked min.

#### METALS
Units: density g/cm3; E GPa; yield, UTS and fatigue MPa; elongation %; k W/mK; cp J/kgK; expansion 1e-6/K; bend = inside radius / thickness.

| Material | Density | E | Poisson | Yield | UTS | Elong. | k | cp | Exp. | Fatigue | Max service C | Min bend r/t |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Brass C36000 H02 | 8.49-8.5 | 97 | 0.31 | 310 (thin flat); 25-50 mm bar min ~170 | 386; bar min 345 | 20-25; bar min 10-15 | 115 | 377-380 | 20.5 (20-300 C) | 138, H02 under 12.7 mm; 1e8 cycles is only the usual CDA convention, R not stated | 120 [s] | nf (sold as rod/bar) |
| Phosphor bronze C51000 H02 | 8.85 | 117-120 | 0.34 | 372; spec min 325 | 455; spec 400-505 | 24; spec min 10 | 82 | 377 | 17.8 | H02 nf; H04 172, 1e8 by convention, R not stated; Wieland rule ~1/3 UTS at 1e7 [s] | 120 (relaxation limit) | H02 0 / 0; H04 0 good way, 1.5 bad way (90 deg, t up to 0.5 mm) |
| Bearing bronze C93200 (cast) | 8.91-8.93 | 100 | 0.34-0.35 | 125 (0.5 % extension); min 138 (ASTM B505) | 240; compressive 315 at 10 % set | 20; min 10 | 58-59 | 377 | 17.3-18 | 110 at 1e8, rotating beam R=-1 | 232 (bearing rating) | n/a, cast |
| Copper C11000 H02 | 8.91 | 117 | 0.33-0.34 | 248-255 | 290 | 14-20 | 391 | 385-394 | 17.0 (20-100 C) | 90 at 1e8, R not stated | nf | 90 deg: 0 good way / 0.5 bad way; 180 deg: 0 / 1.0 |
| Copper C11000 annealed OS050, 1 mm | 8.91 | 117 | 0.33-0.34 | 69 | 221 | 45 | 391 | 385-394 | 17.0 | 76 (OS025 temper) | nf | nf |
| Titanium grade 2 annealed | 4.51 | 105 | 0.34 | 345; min 275 | 485 | 28 | 21.8 | 520-523 | 8.6 | 232 at 1e7, rotating bend R=-1, smooth | 425 continuous, 540 intermittent | 2.5 |
| Ti-6Al-4V annealed | 4.42 | 107-122 | 0.31 | min 828; rod typ 885, sheet typ 980 | min 895; rod 985, sheet 1035 | min 10; typ 12-15 | 6.6 | 580 | 9.0 (0-100 C) | ~500 at 1e7, R=-1, polished bar [c] | 350 (creep resistant to 325) | 4.5 min (3.3 typ) |
| Grey iron class 30 / EN-GJL-200 | 7.2 (GJL-250) | 103-118 (GJL-250) | 0.25-0.26 | none | min 207 (30 ksi); typ 225; GJL-200 range 200-300. Compressive 750 | 0.3-0.8 (GJL-250) | 50 (GJL-250) | 460 at 200 C (GJL-250) | 10.5 to 100 C, 11.7 to 200 C | 97 [s], cycles and R not stated | 343 (650 F, old ASTM A278-53 limit) [s] | n/a, cast |
| Grey iron EN-GJL-250 | 7.2 | 103-118 | 0.24-0.26 | none (Rp0.1 165-228) | 250-350. Compressive 752-1054 | 0.3-0.8 | 50 at 20 C, 48.5 at 100 C | 460 at 200 C | 10.5 / 11.7 | nf | 343 as above [s] | n/a, cast |
| Magnesium AZ31B-H24 | 1.77 | 45 | 0.35 | 180-200 (200 = min, 0.5-6.3 mm) | 270 | 5 min, 8.3 typ | 96-100 | 990 | 26 | ~80 at 1e7, fully reversed, smooth [s] | 150 [s] | 8 at room temp, 2 at ~260 C; annealed 5.5 [s] |
| Zamak 3 die cast | 6.6 | 85.5 | 0.27 | 221 | 283 | 10 | 113 | 419 | 27.4 | 48 at 5e8, rotating bend R=-1; 81 at 1e7 | 95 [s] | n/a, cast |

#### PLASTICS, mechanical and thermal
Grades: moulded data unless marked. Strain is yield / break. HDT is 0.45 / 1.8 MPa.

| Material | Density | E GPa | Poisson | Yield MPa | Break or tensile strength MPa | Strain % | HDT C | Tg C | Continuous C | k | cp | Exp. 1e-6/K |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| POM copolymer (Hostaform C 9021) | 1.41 | 2.85 | 0.35 | 64 | 64 | 9 / 30 | 160 / 104 | -60 | 100 | 0.31 | 1470 | 110 |
| POM homopolymer (stock) | 1.43 | 3.4 | 0.35 | 79 | 79 | nf / 45 | 170 / 135 | -60 | 110 | 0.22-0.24 | 1500 | 122 |
| PA66 dry (Zytel 101L) | 1.14 | 3.1 | 0.37 | 82 | 82 | 4.5 / 25 | 190 / 70 | 70 | 100 (RTI strength 85) | 0.24 | 1680 | 100-110 |
| PA66 conditioned 50 % RH | 1.14 | 1.4 | 0.43 | 55 | 55 | 25 / >50 | nf | 40 | as dry | nf | nf | nf |
| PA66-GF30 dry (Ultramid A3EG6) | 1.36 | 9.6 | 0.35 (rule) | none | 185 | none / 3.9 | 260 / 240 | 48 (stock) | 110 | 0.39 (stock) | 1200 (stock) | 28 along, 88 across |
| PA66-GF30 conditioned | 1.36 | 6.6 | 0.35 (rule) | none | 120 | none / 7.4 | nf | nf | 110 | nf | nf | nf |
| PC (Makrolon 2805) | 1.20 | 2.4 | 0.37 | 66 | 70 | 6.2 / 130 | 137 / 125 | 145 | 120 (RTI 125, with impact 115) | 0.20 | 1200-1300 | 65 |
| PC/ABS (Bayblend T65 XF) | 1.13 | 2.35 | 0.35 [s, Cycoloy MC1300] | 54 | 47 | 4.4 / >50 | 122 / 102 | nf | RTI strength 105, with impact 80 (Cycoloy C1200HF) | 0.2 [s, Cycoloy] | nf | 80-85 |
| ABS (Terluran GP-22) | 1.04 | 2.3 | 0.35 | 45 | 45 (at yield) | 2.6 / 10 | 99 / 94, annealed | 104-105 | 75 | 0.17 | 1260-1680 [s] | 80-110 |
| PP homopolymer (Borealis HF136MO) | 0.905 | 1.5 | 0.42 | 34 | 35.5 (Protolabs) | 9 / 400 (Protolabs) | 85 / 60-65 | -10 | 82-100 | 0.17-0.22 | 1700 | 80-100 |
| HDPE (stock) | 0.95-0.96 | 1.1 | 0.46 | 23 | 15-40 | 9 / >300 | 75 / 43 | below -100 | 77-80 | 0.38-0.40 | 1900 | 180 |
| Cast PMMA (Plexiglas GS) | 1.19 | 3.3 | 0.37 | none | 80 | none / 5.5 | 113 / 105 | 100-105 [s, weak source] | 80 | 0.19 | 1470 | 70 |
| PTFE | 2.15-2.16 | 0.3-0.8 (flexural 0.345-0.62) | 0.46 | 9.0 at 23 C, 5.5 at 70 C | 31 | nf / 400 | 73 / 45 | 20 (as Ensinger lists it) | 260 | 0.25 | 1400 at 20 C | 124 (25-100 C); 790 across the 20-25 C transition |
| PEEK (Victrex 450G) | 1.30 | 4.0 | 0.40 | 98 | 98 | 5 / 45 | >260 / 152 | 143 | 250-260 stock; RTI 240, with impact 180 | 0.29 | 1100 | 45 along, 55 average |
| HIPS (sheet and moulding) | 1.04-1.05 | 1.7 | 0.41 [s] | 19-24 | 16-18 | 3.9 at max stress / 35-50 | nf / 82-84 | 100 [s] | 70 | 0.16 | 1400 [s] | 80 |

#### PLASTICS, design values
Friction is dry vs steel. Shrinkage %. Wall mm.

| Material | Friction | Fatigue MPa | Snap strain %, once / repeated | Creep modulus 1000 h, 23 C | Shrinkage | Draft deg | Wall |
|---|---|---|---|---|---|---|---|
| POM copolymer | 0.20-0.35; dynamic 0.18 | 20 at 1e7, R=-1, 10 Hz | nf for copolymer | 1.30 GPa, stress not stated | 2.0 | 0-0.25 shallow, 0.5 deep (Delrin) | 0.76-3.05 |
| POM homopolymer | dynamic 0.20 | nf as a number | Delrin 100: 8 / 2-4; Delrin 500: 6 / 2-3 | nf | 2.0-3.5 (POM) | as above | 0.76-3.05 |
| PA66 dry | 0.30-0.40; dynamic 0.25 | 33 at 1e6 flexural [c]; ~35 at 1e6 axial R=-1 [c] | 4 / 2 | nf dry | 1.4 | 0-0.125 shallow, 0.25-0.5 deep; BASF 1-2 | 0.76-2.92 |
| PA66 conditioned | as dry | 23 at 1e6 flexural [c]; ~21-24 at 1e6 axial R=-1 [c] | 6 / 3 | 0.60 GPa at 6 MPa [c, d], Ultramid A3K | 1.4 | as dry | 0.76-2.92 |
| PA66-GF30 dry | nf | 56 at 1e6, 52 at 1e7, tension-compression [c] | 0.8-1.2 / 0.5-0.7 | nf | 0.5 along, 1.1 across | 0.25-0.5 shallow, 0.5-1 deep; BASF 1-2 | 0.76-2.92 (nylon) |
| PA66-GF30 conditioned | nf | 46 at 1e6, 39 at 5e6 [c] | 1.5-2.0 / 1.0 | nf | same | same | same |
| PC | 0.45-0.55 | 24-31 at 1e7, R not stated [s, Granta-derived Scribd upload, low confidence] | 4 / 2.4 [d] | 1.90 GPa, stress not stated | 0.6-0.8 | min 1.5, rec. 2 [s] | 1.0-3.8 |
| PC/ABS | nf | nf | 2.5 / 1.5 | nf | 0.5-0.7 | general | nf |
| ABS | 0.50-0.65 | nf | nf reliable; amorphous rule gives 1.8 / 1.1 [d] | nf | 0.4-0.7 | general | 1.14-3.56 |
| PP | 0.25-0.30 | nf | nf | nf | 1.0-2.0 | min 1, rec. 2 [s] | 0.9-3.8 |
| HDPE | 0.20-0.29 | nf | nf | nf | 1.5-3.0 | min 0.5, rec. 1.5 [s] | 0.76-5.1 |
| Cast PMMA | 0.45-0.60 | 18 at 1e6 flexural, sheet [s]; 21 amplitude at 1e5, R=0, structural acrylic | nf (maker's safe stress 5-10 MPa) | nf | n/a cast (moulded 0.2-1.0) | general, moulded only | 0.64-12.7 (moulded) |
| PTFE | static 0.05-0.08; dynamic 0.10-0.13 | nf | nf | 0.17 GPa at 3.45 MPa (~2 % strain, extrapolated line) [c, d] | n/a, not normally injection moulded | n/a | n/a |
| PEEK | 0.18 dynamic | 88 max stress at 1e7, R=0.1, 5 Hz [c] | nf | 3.2 GPa at 20 MPa [c, d] | 1.0 along, 1.3 across | general | 0.5-5.1 |
| HIPS | 0.40-0.50 (PS) | nf | nf | nf | 0.2-0.8 (PS); PS 456EB 0.6 along [s] | general | 0.9-3.8 |

"General" draft = Protolabs: 0.5 min on vertical faces, 2 for most parts, 3 for light texture and shut-offs, 5+ for heavy texture.

#### DISAGREEMENTS OVER 10 %
**Metals**
- C36000: yield 310 (National Bronze, Protolabs) vs 140 (makeitfrom H02); it falls strongly with section size. k 115 vs 120 is within 10 %.
- C51000: max service 120 C (Wieland) vs 190 C (makeitfrom).
- C93200: max service 160 C (makeitfrom) vs 232 C (McMaster) vs 260 C (Motion/Bunting).
- C11000 H02: elongation 14 (National Bronze) vs 20 (Aurubis); bend 0-0.5t (Aurubis) vs ~2.5t (Metals Suppliers Online).
- Ti grade 2: Poisson 0.32 vs 0.34 vs 0.37; k 21.8 (TIMET) vs 16.4 (Aerospace Metals, Fine Tubes); E 105 vs 120.
- Ti-6Al-4V: Poisson 0.31 vs measured mean 0.342 (range 0.287-0.391, TIMET manual); fatigue 500 (bar) vs 380-400 (as-rolled sheet, R=-1, 1e7) [c]; k 6.6 vs up to 7.5.
- Grey iron: E 103-118 vs 180 (makeitfrom, looks wrong) vs 92 (Matmatch); Poisson 0.25 vs 0.29 (makeitfrom).
- AZ31B: yield 180 (makeitfrom) vs 200 (Smiths min, AZoM); elongation 8.3 vs 15 (AZoM, generic); fatigue 80 (Waterloo) vs 100 (makeitfrom, basis not stated).
- Zamak 3: E 85.5 vs 96 (Wikipedia/Nyrstar); yield 221 (Lakeside) vs 208 (Wikipedia) vs 276 (zinc.org, 1.5 mm); UTS 283 vs 268 vs 315; elongation 10 vs 6.3 vs 7.7.

**Plastics**
- POM-C: k 0.31 (Hostaform) vs 0.39 (Ensinger); expansion 110 vs 130; creep modulus 1.30 (CAMPUS, tensile) vs ~1.55 GPa (Hostaform manual, flexural, 10 MPa, 20 C) [c]; shrinkage 2.0 vs 2.0-3.5 (Rosti).
- PA66: E dry 3.1 vs 3.5 (Ensinger stock); Poisson dry 0.37 vs 0.41 (Professional Plastics); k 0.24 vs 0.36 (Ensinger); cp 1680 vs 1500 (Ensinger, DuPont guide); expansion 100-110 vs 81 (DuPont guide); HDT 1.8 MPa 70 vs 100 (Professional Plastics); Tg 70 vs 60 vs 47; conditioned creep modulus 0.60 (BASF chart) vs 0.82 GPa (Zytel sheet, stress not stated); friction 0.30-0.40 vs 0.25.
- PA66-GF30: E 9.6 and strength 185 moulded vs 5.5 and 91 extruded stock (Ensinger); k 0.39 vs 0.23 (Professional Plastics); snap strain DuPont 0.8-1.2 dry / 1.5-2.0 conditioned vs 1.9 / 3.7 from Bayer's half-of-break-strain rule [d].
- PC: k 0.20 vs 0.25 (Ensinger); expansion 65 vs 80 (Ensinger); friction 0.45-0.55 (Bayer) vs 0.31 (Goodfellow); break strain 130 vs 90.
- PC/ABS: Bayblend expansion 80-85 vs Cycoloy 72.
- ABS: E 2.3 vs 1.7 and yield 45 vs 32 (Ensinger stock) vs 38.6 (Roechling); continuous 75 C (Ensinger) vs 106 C (Roechling, above its own HDT, so suspect); friction 0.50-0.65 (Bayer) vs 0.35 (Roechling); snap strain 6-7 % in second-hand BASF copies vs ~2 % in a search extract, neither verified.
- PP: E 1.5 vs 1.3 (INEOS, Protolabs) vs 2.0 (Ensinger, stabilised); HDT 0.45 MPa 85 (Borealis) vs 99 (Protolabs, SIMONA); expansion 80-100 (INEOS) vs 160 (SIMONA); continuous 82 (Protolabs) vs 100 (SIMONA, Roechling).
- HDPE: yield 23 vs 28-30 (SABIC, SIMONA US); HDT 1.8 MPa 43 vs 32 (Polifil); k 0.38-0.40 vs 0.49 (INEOS); cp 1900 vs 2250 (INEOS); expansion 180 vs 120 (INEOS); friction 0.20-0.25 vs 0.29; Poisson 0.46 vs 0.5 (INEOS, rounded).
- PMMA: HDT 113/105 (cast) vs 105/95 (generic).
- PTFE: strength 31 and break 400 % (DuPont) vs 22 and 220 % (Ensinger); HDT 73/45 vs 122/56, both in the same DuPont handbook; cp 1400 (20 C) vs 1200 (40 C) vs 1000; k 0.25 vs 0.20; friction 0.05-0.13 (DuPont) vs 0.12-0.22 (Bayer).
- PEEK: strength 98 vs 116 (Ensinger); break strain 45 vs 15 (Ensinger); cp 1100 (Ensinger) vs 1340 (Professional Plastics), and AZoM's 320 looks like a unit error; friction 0.18 vs ~0.30 (Solvay slide, grade unclear) [s].
- HIPS: HDT 1.8 MPa 82-85 vs 74 (Perspex); k 0.16 vs 0.22 (makeitfrom); expansion 80 vs 100 (Perspex); Poisson 0.41 (makeitfrom, HIPS) vs 0.33-0.35 (general PS); cp 1400 vs 1200 (general PS).

#### SOURCES
**Shared**
- Friction, PC and PC/ABS snap strain, snap rules: Bayer "Snap-Fit Joints for Plastics", fab.cba.mit.edu/classes/S62.12/people/vernelle.noel/Plastic_Snap_fit_design.pdf
- POM-H and PA66 snap strain, draft: DuPont "General Design Principles Module I" Tables 10.06 and 3.01, emcoplastics.com copy
- Wall and draft: Protolabs, protolabs.com/services/injection-molding/plastic-injection-molding/design-guidelines ; PEEK wall: fictiv.com/specifications/injection-molding
- Shrinkage cross-check: Rosti, rosti.com/wp-content/uploads/2024/01/ROS-Shrink-Rate-Guide.pdf
- Poisson and generic thermal: Professional Plastics, professionalplastics.com/professionalplastics/content/downloads/MechanicalPropertiesofPlastics.pdf and .../ThermalPropertiesofPlasticMaterials.pdf
- Dynamic friction (ASTM D3702): Lube-Tech No. 106, cdn.toxicdocs.org/38/38EqNRxZqNR58VrL3wk4GjY3/38EqNRxZqNR58VrL3wk4GjY3.pdf
- Stock values, continuous temperature: Ensinger "Engineering plastics" manual pp. 88-97 and ensingerplastics.com product pages
- PC, PP and PE draft figures: a table quoted in search results only

**Metals**
- C36000: National Bronze nationalbronze.com/C36000_Free_Cutting_Brass.php ; Protolabs protolabs.com/media/a0yjqykb/2026-026-cnc-material-data-sheet_brass-c360.pdf ; NBM Metals cdn.shopify.com/s/files/1/0704/4335/files/NBM-Metals-C36000.pdf ; AZoM ArticleID=6391 ; ezlok.com/brass-properties ; makeitfrom
- C51000: Wieland B15 wieland.com/da/content/download/9884/file/B15_RP_EN.pdf ; nationalbronze.com/C51000_Phosphor_Bronze.php ; AZoM ArticleID=6415 ; makeitfrom
- C93200: AZoM ArticleID=6294 ; Concast concast.com/c93200.php ; mcmaster.com/product/2962T1 ; motion.com/products/sku/00022276 ; makeitfrom
- C11000: nationalbronze.com/pdfs/C11000.pdf ; Aurubis aurubis.com/dam/jcr:ec116d17-1541-419a-a897-ad31b4fa6c93/c11000-cu-etp-us.pdf ; AZoM ArticleID=6312 ; Austral Wright ; metalsuppliersonline.com/browse/copper/c11000
- Ti grade 2: TIMET timet.com/documents/datasheets/cp-grades/timetal-50a.pdf and timet.com/assets/local/documents/technicalmanuals/TiAlloys.pdf ; aerospacemetals.com/wp-content/uploads/2023/07/Titanium-Grade-2-Annealed-Data-Sheet.pdf ; Arnold Magnetics ; Rolled Alloys
- Ti-6Al-4V: TIMET timet.com/documents/datasheets/alpha-and-beta-alloys/timetal-6-4.pdf and technicalmanuals/TIMETAL_6-4_Properties.pdf (Fig. 29 for fatigue)
- Grey iron: mfgrobots.com/Article/material/metal/39356.html ; totalmateria.com/en-us/material/1403010 and 1403058 ; AZoM ArticleID=3864 ; Matmatch minfm36366 ; makeitfrom ; temperature from ASTM STP 1959 abstract store.astm.org/stp48314s.html [s]
- AZ31B: AZoM ArticleID=6707 ; Smiths smithshp.com/assets/pdf/magnesium/az31b-magnesium-english.pdf ; Univ. Waterloo uwspace.uwaterloo.ca/items/0c45be33-c100-4b5c-bfca-686feb15aaeb ; The Fabricator (warm forming, part III) [s] ; makeitfrom
- Zamak 3: zinc.org diecasting.zinc.org/properties/en/alloy_properties/eng_prop_mechanical-properties/ and .../eng_prop_a_physical-properties/ ; Lakeside Casting "zinc properties table" PDF ; en.wikipedia.org/wiki/Zamak ; makeitfrom

**Plastics**
- POM-C: Celanese CAMPUS sheet plasticker.de/docs/recybase/41683_1747933985.pdf ; Hostaform manual s3.amazonaws.com/static.entecpolymers.com/v3/uploads/pdfs/POM-Hostaform-Product-Manual.pdf ; Ensinger TECAFORM AH
- POM-H: Ensinger TECAFORM AD ; Professional Plastics ; DuPont design guide
- PA66: Zytel 101L sheets quickparts.com/wp-content/uploads/2023/04/zytel®-101l-nc010-gb.pdf and protolabs.com/media/tcebrq5j/zytel-101l.pdf ; DuPont Zytel/Minlon guide formerra.com/sites/default/files/2021-07/minlon-and-zytel-design-info.pdf (fatigue) ; BASF Ultramid brochure Fig. 20 (creep), download.basf.com
- PA66-GF30: BASF A3EG6 EQ download.basf.com/p1/8a8081c57fd4b609017fd663e99d3c9d/en/ULTRAMID%25C2%25AE_A3EG6_EQ ; DuPont guide as above (fatigue on Zytel 70G30HSL) ; BASF brochure Fig. 22 agrees: ~54 MPa at 1e6 dry for a similar glass-filled grade, A3WG7 ; Ensinger TECAMID 66 GF30
- PC: Covestro protolabs.com/media/3z2llptj/makrolon-2805.pdf and plasticker.de/docs/recybase/36847_1743420169.pdf ; Goodfellow via AZoM ArticleID=1934 ; Ensinger TECANAT ; fatigue scribd.com/document/697063903 [s]
- PC/ABS: Covestro protolabs.com/media/y5hnhojw/bayblend_t65_xf_iso_en.pdf ; SABIC protolabs.com/media/socff1cn/cycoloy-c1200hf.pdf ; SABIC Cycoloy MC1300 sheet, sukeplastics.com [s]
- ABS: protolabs.com/media/wyxjrany/terluran-gp-22.pdf and quickparts.com copy ; Ensinger TECARAN ABS ; Roechling Polystone ABS sheet 717954 ; NETZSCH polymer pages (cp) [s] ; Wikipedia (Tg) [s]
- PP: Borealis borealisgroup.com/storage/Datasheets/HF136MO-PDS-REG_WORLD-EN-V7-PDS-WORLD-24740-PDS_HF136MO_7_26032025.pdf ; INEOS "Typical Engineering Properties of Polypropylene" ineos.com/.../ineos-engineering-properties-of-pp.pdf ; protolabs.com/media/1021513/polypropylene_homopolymer.pdf ; SIMONA PP-H, curbellplastics.com ; Roechling PPs (cp; flame-retardant grade)
- HDPE: SIMONA professionalplastics.com/professionalplastics/content/Simona-HDPE-Datasheet-2019.pdf ; s-polytec.de/media/attachment/file/d/a/data_sheet_pe-hd_2016.pdf ; Roechling Polystone G HD 590976 ; INEOS "Engineering Properties of HDPE" (service.polymech.info copy) ; designerdata.nl
- PMMA: Roehm Plexiglas GS/XT igepa.ee/wp-content/uploads/2017/06/211-1-PLEXIGLAS-GS-XT-en.pdf ; fatigue mdpi.com/2075-5309/15/20/3677 and the self-reinforced PMMA study [s]
- PTFE: DuPont "Teflon PTFE Properties Handbook" cdn.toxicdocs.org/K6/K6RD4NNj8dVar4pb7aORgak4X/K6RD4NNj8dVar4pb7aORgak4X.pdf (Tables 1, 8, 10, 15; Fig. 7b) ; Ensinger TECAFLON
- PEEK: Victrex protolabs.com/media/n3vggz1p/victrex_tds_450g.pdf and Victrex properties guide 09-2018, cdn.victrex.com ; Goodfellow via AZoM ArticleID=1882 ; Ensinger TECAPEEK
- HIPS: 3A Composites display.3acomposites.com/files/downloads/products/en/styrenics/EN_POLYCASA_HIPS_ProductGuide.pdf ; plasticker.de/docs/recybase/34738_1743060907.pdf ; protolabs.com/media/1021517/ps-hips.pdf ; Perspex polystyrene sheet ; makeitfrom ; Styrolution PS 456EB, materialdatacenter.com [s]

## Wood, composites, rubber and the rules for making parts

**Marks:** no mark = read on an opened page or document. (S) = seen only in a search-result summary, page not opened or blocked. (D) = derived, method given. FLAG = two sources differ by more than 10%. ∥ / ⊥ = along / across the face grain or grain. Web pages in Part D (not PDFs) were read through a page-summarising tool, not checked line by line.

### PART A: WOODS AND SHEETS (about 12% moisture content)

#### A1 Solid wood (clear, straight-grained mean values)
| Property | White oak (Q. alba) | Ponderosa pine | Radiata pine | Yellow birch (veneer reference) |
|---|---|---|---|---|
| Specific gravity (dry weight / 12% volume) | 0.68 | 0.40 | 0.42 (green volume) | 0.62 |
| Density kg/m3 (D: SG x 1.12) | 762 | 448 | not derived | 694 |
| E along grain, bending, MPa | 12,300 | 8,900 | 10,200 | 13,900 |
| E along grain, shear-corrected +10%, MPa (D) | 13,530 | 9,790 | 11,220 | 15,290 |
| ET/EL, ER/EL | 0.072, 0.163 | 0.083, 0.122 | not found | 0.050, 0.078 |
| ET, ER MPa (D, on uncorrected E) | 886, 2,005 | 739, 1,086 | not found | 695, 1,084 |
| GLR/EL, GLT/EL, GRT/EL | 0.086, not given, not given | 0.138, 0.115, 0.017 | not found | 0.074, 0.068, 0.017 |
| GLR, GLT, GRT MPa (D) | 1,058, –, – | 1,228, 1,024, 151 | not found | 1,029, 945, 236 |
| Poisson LT, LR | 0.428, 0.369 | 0.400, 0.337 | not found | 0.451, 0.426 |
| Bending strength (MOR) MPa | 105 | 65 | 80.7 | 114 |
| Tension ∥ MPa | not found for the species. Overcup oak (same group) 77.9 green x 1.32 = 103 (D) | 57.9 green x 1.13 = 65 (D) | not found | not found |
| Compression ∥ MPa | 51.3 | 36.7 | 41.9 | 56.3 |
| Compression ⊥ MPa (proportional limit) | 7.4 | 4.0 | not found | 6.7 |
| Tension ⊥ MPa | 5.5 | 2.9 | not found | 6.3 |
| Shear ∥ MPa | 13.8 | 7.8 | 11.0 | 13.0 |
| Conductivity across grain W/mK (±20%) | 0.19 | 0.12 | not found | 0.18 |

| All solid wood | Value |
|---|---|
| Conductivity along grain | 1.8 x the across-grain value (range 1.5–2.8) |
| Specific heat, 20 °C, 12% MC | 1.62 kJ/kgK (D, Handbook equations); oven-dry 1.24 |
| Expansion along grain | 3.1–4.5e-6 /K |
| Expansion across grain, G0 = oven-dry SG | radial (32.4·G0 + 9.9)e-6; tangential (32.4·G0 + 18.4)e-6 /K |
| Fatigue, % of static strength | Bending: R=0 40% at 30M; R=-1 30% at 30M; R=0.1 60% at 2M. Tension ∥: R=0.1 50% at 30M; R=0 60% at 3.5M. Compression ∥: R=0.1 75% at 3.5M. Shear ∥ (glulam): 45% at 30M |
| Temperature | Reversible effects below 100 °C. Permanent strength loss begins with long exposure at 66 °C |
| Load for 10 years | about 60% of short-term strength |
| Rolling shear | 18–28% of shear ∥ |

- Source, mechanical: USDA Forest Products Laboratory, Wood Handbook FPL-GTR-282 (2021) ch. 5, https://research.fs.usda.gov/download/treesearch/62244.pdf
- Source, thermal and density: Wood Handbook FPL-GTR-190 (2010) ch. 4, https://research.fs.usda.gov/download/treesearch/37428.pdf
- Scots pine (S): E 10.1 GPa, bending 81.8 MPa. Finnish study, Forests 2024, jukuri.luke.fi/bitstream/10024/554807

#### A2 Birch plywood, Finnish (strengths are characteristic 5% values, moduli are means)
| Nominal mm (plies) | Bending ∥/⊥ | Compression ∥/⊥ | Tension ∥/⊥ | E bending ∥/⊥ | E tension & compression ∥/⊥ | Planar (rolling) shear ∥/⊥ | G planar ∥/⊥ |
|---|---|---|---|---|---|---|---|
| 6.5 (5) | 50.9/29.0 | 29.3/22.8 | 42.2/32.8 | 12737/4763 | 9844/7656 | 3.20/1.78 | 169/123 |
| 9 (7) | 45.6/32.1 | 28.3/23.7 | 40.8/34.2 | 11395/6105 | 9511/7989 | 2.68/2.35 | 206/155 |
| 12 (9) | 42.9/33.2 | 27.7/24.3 | 40.0/35.0 | 10719/6781 | 9333/8167 | 2.78/2.22 | 207/170 |
| 15 (11) | 41.3/33.8 | 27.4/24.6 | 39.5/35.5 | 10316/7184 | 9223/8277 | 2.62/2.39 | 207/178 |
| 18 (13) | 40.2/34.1 | 27.2/24.8 | 39.2/35.8 | 10048/7452 | 9148/8352 | 2.67/2.34 | 206/183 |

(all MPa)

| Other | Value |
|---|---|
| Density | mean 680, characteristic 630 kg/m3 |
| Panel shear (in plane) | strength 9.5 MPa, G 620 MPa, all thicknesses |
| Conductivity | 0.147 W/mK at 9.3% MC; 0.175 at 26% |
| Highest service temperature | 100 °C, many up to 120 °C; lowest -200 °C |
| Moisture movement per 1% MC | 0.015% in plane; 0.3–0.4% in thickness |
| Expansion | no number ("can generally be disregarded"). Proxy (S): birch-type LVL 3.5–5.0e-6 /K along fibre, Metsä Kerto manual |
| Fatigue | value at 1e6 not found. (S) about 10,000 cycles at 80%, iitf.lbtu.lv TF312.pdf |
| Poisson, through-thickness E, through-thickness tension and compression, specific heat | not found (nearest proxies: yellow birch column; 1.62 kJ/kgK) |

- Source: Finnish Forest Industries Federation, Handbook of Finnish Plywood, https://koskisen.fi/wp-content/uploads/materials/Handbook-of-Finnish-Plywood.pdf

#### A3 MDF
| Thickness mm | Bending MPa (min) | E bending MPa (min) | Internal bond MPa (min) | Density: Swiss Krono / Finsa |
|---|---|---|---|---|
| >6–9 | 23 | 2700 | 0.65 | 770 / 740–770 |
| >9–12 | 22 | 2500 | 0.60 | 760 / 720–735 |
| >12–19 | 20 | 2200 | 0.55 | 750 / 675–720 |
| >19–30 | 18 | 2100 | 0.55 | 730 / 655–675 |

| Other | Value |
|---|---|
| Typical (not minimum) values | MOR 35.9 MPa, E 3,590 MPa; eight mills: density 710–950, MOR 23.2–39.3, E 2,980–4,380, internal bond 0.71–1.94 |
| Elastic constants, lab panel 786 kg/m3, ~7% MC | E in plane 2,226; E thickness 59.9; G through-thickness 135.7 MPa; Poisson in plane 0.25, in-plane/thickness 0.32 |
| Same at 9.5% MC | E 1,868; E3 41.9; G13 92.0; Poisson 0.26, 0.26 |
| G in plane | 880 MPa (D, E/2(1+ν), E 2,200) |
| Conductivity | 0.12–0.13 W/mK |
| Specific heat, expansion, compression in plane | (S) 1.7 kJ/kgK; 12e-6 /K; ~10 MPa (makeitfrom.com) |
| Fatigue | 30% of MOR survives 1e6 cycles or more; failures start at 40%, rapid at 50% |
| In-plane tension, planar shear strength, highest service temperature | not found |

- Source, EN 622-5 Table 3 minimums: https://www.swisskrono.com/pl-en/products/interiors/mdf-boards/technical-data/ and Finsa, https://cdn.shopify.com/s/files/1/0882/9314/files/MDF_3.2_MM_DATA_SHEET.pdf
- Source, typical: Wood Handbook FPL-GTR-190 ch. 12, https://research.fs.usda.gov/download/treesearch/37420.pdf
- Source, elastic constants: Laval University, https://giref.ulaval.ca/~deteix/bois/rapport/article2_complete_15janv.pdf
- Source, fatigue: Bao & Eckelman, Forest Products Journal, https://forestprod.org/knowledge-base/fatigue-life-and-design-stresses-for-wood-composites-used-in-furniture/
- FLAG bending: 18–23 (EN minimum) vs 35.9 MPa (typical). FLAG E: 2,100–2,700 vs 3,590 MPa. FLAG internal bond: 0.55–0.65 vs 0.71–1.94. FLAG conductivity: 0.12–0.13 (Finsa) vs 0.3 (S, makeitfrom).

### PART B: COMPOSITES

#### B1 Quasi-isotropic carbon/epoxy sheet, standard modulus
| Property | Autoclave AS4/8552 plain weave [25/50/25] | Commercial infused sheet, 1 / 2 / 3 mm (Easy Composites CFS-RI) |
|---|---|---|
| Density g/cm3 | 1.57 (prepreg data, 55.3% fibre) | 1.33 / 1.41 / 1.47 |
| Tension, 0/90 | 578 MPa | 503 / 558 / 644 MPa |
| Tension, 45° | not listed separately | 557 / 622 / 443 MPa |
| E, 0/90 | 46.5 GPa | 37.2 / 43.9 / 47.4 GPa |
| E, 45° | not listed separately | 32.3 / 34.5 / 27.1 GPa |
| Compression, Ec | 624 MPa, 43.4 GPa | not found |
| Poisson in plane | 0.320 | not found |
| G in plane | 17.6 GPa (D, E/2(1+ν)) | not found |
| Interlaminar shear (short beam) | 89.6 MPa dry; 43.2 hot-wet | not found |
| Through-thickness tension (curved beam) | 73.9 MPa | not found |
| Tg | 203 °C dry, 167 °C wet | 80 °C |

| Other | Value |
|---|---|
| Through-thickness E | proxy: UD 90° modulus 10 GPa (Hexcel). (S) 10.7 GPa measured on braid, NASA ntrs 20190029596 |
| Conductivity | through 0.73–0.81; in plane 2.9–3.9 W/mK (AS4/3501-6) |
| Specific heat | about 1.02–1.04 kJ/kgK at 50–60% fibre (read from a paper's model, low confidence) |
| Expansion in plane | 2.1e-6 /K (0/90 fabric sheet, not QI) |
| Fatigue | open-hole QI T800S: 45% of open-hole strength at 1e7, R=0.1. AS4/3501-6 [0/±45/90]s3 was tested to 1e6 at 60% of UTS (abstract only). Unnotched fraction at 1e6: not found |

- NCAMP NCP-RP-2010-011 Rev B: https://wichita.edu/industry_and_defense/NIAR/Documents/NCP-RP-2010-011-Rev-B-Hexcel-8552-AS4-3K-PW-11-15-12-FINAL-SAR.pdf
- Easy Composites: https://media.easycomposites.co.uk/datasheets/EC-TDS-High-Strength-Carbon-Sheet.pdf
- Hexcel HexPly 8552: https://energy.ornl.gov/CFCrush/materials/uou/8552_eu.pdf
- Conductivity: Hind, uOttawa thesis (2010), https://ruor.uottawa.ca/bitstreams/2964615e-41b4-42a9-ab0e-25a2aab13198/download
- Expansion: Goodfellow via RS, https://assets.rs-online.com/v1699614257/Datasheets/94dbd134a6050eb5ac2e6e0ad5307516.pdf ; https://www.azom.com/article.aspx?ArticleID=1995
- Specific heat: PMC6480929. Fatigue: PMC7733007 and https://www.osti.gov/biblio/237727
- FLAG Tg: 80 °C (infused) vs 203 °C (autoclave); this depends on the resin and cure. FLAG E 0/90: 37.2 (1 mm) vs 46.5 GPa. FLAG density: 1.33 vs 1.57. FLAG through-thickness tension: 73.9 vs 43.0 MPa (S, AS4/3501-6, ASTM STP1002). Goodfellow 0/90 sheet (E 70 GPa, tension 600, G 5 GPa, shear 90 MPa) is a different layup, not a true conflict.

#### B2 Unidirectional and pultruded carbon
| Property | UD AS4/8552 | Pultruded rod >0.156 in (Goodwinds) | Goodfellow rod | Easy Composites pultrusion |
|---|---|---|---|---|
| Tension ∥ / ⊥ MPa | 2207 / 81 | 1720 / – | 1100–1900 / 50 | 400–500 / – |
| E ∥ / ⊥ GPa | 141 / 10 | 138 / – | 120–140 / 10 | 28–40 / – |
| Compression ∥ / ⊥ MPa | 1531 / – (Ec 128 GPa) | rods <0.156 in: 1,900 (Ec 131 GPa) | 800–1300 / 50–250 | not found |
| Interlaminar shear MPa | 128 | shear 41.3 | not found | 30–40 |
| In-plane shear MPa | 114 | – | – | – |
| Density g/cm3 | 1.58 | 1.5 | 1.6 | 1.3–1.5 |
| Expansion ∥ / ⊥ e-6 /K | not found | -0.2 / – | -0.3 to -0.7 / 28 | not found |
| Tg or highest service | see B1 | Tg 100 °C (rods <0.156 in) | – | 80 °C |
| Conductivity ∥ / ⊥ W/mK | 6.4–7.3 / 0.70–0.85 (AS4/3501-6, uOttawa) | – | – | – |

- Goodwinds: https://www.aircraftspruce.com/catalog/pdf/Goodwinds%20RodsTubes%20Specs.pdf ; Easy Composites: https://media.easycomposites.eu/datasheets/EC-TDS-Carbon-Fibre-Pultrusions.pdf
- FLAG pultruded: tension 400–500 (Easy Composites) vs 1,720 MPa (Goodwinds); E 28–40 vs 138 GPa.

#### B3 G10 / FR4
| Property | Values by source |
|---|---|
| Density g/cm3 | 1.85 (Acculam, Gund); 1.90 (Röchling, PAR); 1.8–2.0 (EN 60893 via Hippe) |
| Tension MPa, lengthwise / crosswise | 276/241 min (Acculam chart); 430/– (Gund); 440 (Röchling); 300 min (EN 60893); 220 (PAR) |
| Bending MPa | >448 / >345 (Acculam); 552/483 (Gund); 540 (Röchling); 492 (PAR); 340 min (EN) |
| E, bending GPa | 18.6/15.2 (Acculam); 20/18 (Gund); 24 (Röchling); 22 min (EN) |
| E, tension GPa | 24 / 21 (Wikipedia FR-4) |
| Compression MPa, flatwise / edgewise | >415 / 241 (Acculam); 455/– (Gund); 580/– (Röchling); 350/– min (EN) |
| Interlaminar shear | 30 MPa min (EN 60893 EP GC 202) |
| Punch shear | 148 MPa (Gund) |
| Poisson | 0.136 / 0.118 (Wikipedia) |
| Conductivity through / in plane W/mK | 0.29–0.34 / 0.81–1.06 (Wikipedia); 0.60 / 0.85 (NIST G-10CR at 293 K, evaluated from fit) |
| Specific heat | 0.977 kJ/kgK (NIST fit) |
| Expansion e-6 /K, in plane / through | 10 (Acculam); 15 (Gund); 14, 12 / 70 (Wikipedia); 11.8 / 42.7 (NIST) |
| Continuous service | 130 °C (Gund, Röchling, EN, PAR); 140 °C mechanical (Acculam). Tg 127 °C (S) |
| Fatigue | (S) bending R=0.1: all samples failed before 2M cycles even at 25% of bending strength (TA Instruments EF035). Fraction at 1e6: not found |
| Through-thickness E and tension | not found |

- Acculam: https://www.polymershapes.com/wp-content/uploads/2020/04/Polymershapes_Accurate_DataSheet-Acculam-Epoxyglas-G10-FR4.pdf
- Gund: https://thegundcompany.com/wp-content/uploads/2024/03/NEMA-FR4-Glass-Epoxy-Laminate-by-The-Gund-Co.pdf
- Röchling Durostone EPF S3 data sheet (roechling.com, item 716656); PAR: https://par.uk.com/files/1306%20FR-4.pdf
- EN 60893 minimums: Hippe catalogue, https://cdn.techpilot.com/public/119715/documents/1d67fc54-5cc0-4ab4-a616-d57b1ae81fd9/katalog_hippe.pdf
- https://en.wikipedia.org/wiki/FR-4 ; NIST: https://trc.nist.gov/cryogenics/materials/G-10%20CR%20Fiberglass%20Epoxy/G10CRFiberglassEpoxy_rev.htm
- FLAG tension 220 vs 440 MPa. FLAG bending modulus 18.6 vs 24 GPa. FLAG through-conductivity 0.29–0.34 vs 0.60. FLAG through-expansion 70 vs 43e-6. FLAG in-plane expansion 10 vs 15e-6. FLAG flatwise compression 415 vs 580 MPa.

### PART C: RUBBERS

#### C1 Young's modulus from hardness, MPa
| Method | 50A | 60A | 70A |
|---|---|---|---|
| Gent formula (D) | 2.46 | 3.61 | 5.52 |
| BS 903 erf relation (D) | 2.24 | – | 5.29 |
| Qi/Joyce/Boyce (D) | 3.43 | 5.88 | 10.1 |
| Published natural-rubber tables, E | 2.2–2.76 | 3.45–4.45 | 5.4–7.5 |
| Same tables, G (Lindley's G) | 0.60–0.79 (0.63) | 0.79–1.14 (0.89) | 1.08–1.79+ (1.22) |

- https://en.wikipedia.org/wiki/Shore_durometer ; tables: UT Austin CTR report 1304-2, Table 3.2, https://utw10109.utweb.utexas.edu/pdfs/1304-2.pdf
- FLAG: Qi/Joyce/Boyce is 40–80% above Gent. Gent agrees with the published tables. E = 3G for soft gum, 4G or more for filled rubber (same report).

#### C2 Properties
| Property | Silicone 50A | NBR 70A | EPDM 70A |
|---|---|---|---|
| Density g/cm3 | 1.11–1.17 (S, Dow LSR); 1.2 for a 60A sheet | 1.23–1.25 | 1.13 sulphur / 1.15 peroxide |
| Tensile MPa | 8.0 (sheet) / 10 (high tear) | 14.3–14.5 | 11.5 / 17 |
| Elongation % | 370 / 750 | 345–390 | 380 / 210 |
| Stress at 100% MPa | not found | 4.8 | 3.5 / 4.5 |
| Tear N/mm | 12.8 / 38 | 49 (die B); 4 (trouser) | 50 (C) / 32 (C) |
| Service °C | -60 to +230 / -60 to +200 | -30 to +100 or +120 | -45 to +110 / -65 to +150 |
| Conductivity W/mK | 0.24 (TYM); 0.14 (Electronics Cooling); 0.22 (S, NETZSCH) | 0.24 | 0.26 (S, NETZSCH); 0.2 (S) |
| Specific heat kJ/kgK | 1.3–1.5 (S) | 1.93–1.96 (S, NETZSCH); 1.35 (S, makeitfrom) | 1.8–2.0 (S) |
| Expansion e-6 /K, Parker (converted from /°F) | 180 | 112 | 160 |
| Expansion e-6 /K, other | 190–255 (S) | 150–180 (S) | 180 (S) |
| Friction, static / moving, dry (counterface not stated) | not found | 1.10/1.02 and 2.10/2.33 (two compounds) | 0.57/0.64 |
| Friction, lubricated | not found | 0.15–0.17 / 0.09–0.17 | 0.18/0.17 |

- Silicone: TYM, https://cdn.shopify.com/s/files/1/1087/2094/files/Silicone_Rubber_Sheet_Data_Sheet.pdf ; Viking SILVAC50SH, https://www.vikingextrusions.co.uk/wp-content/uploads/2025/01/SILVAC50SH.pdf
- NBR and EPDM: Freudenberg data sheets NB702717, NB701602, EP704808, EP703904, e.g. https://products.fst.com/medialibrary/materialdatasheets/70 NBR NB702717_en.pdf
- Expansion: Parker O-Ring Handbook ORD 5700, Table 2-5, https://nfc.arizona.edu/sites/default/files/2022-02/parker_o-ring_handbook.pdf
- Conductivity: https://www.electronics-cooling.com/2001/11/the-thermal-conductivity-of-rubbers-elastomers/ ; friction: https://www.mnrubber.com/?p=3331
- FLAG silicone conductivity 0.14 vs 0.24. FLAG NBR specific heat 1.35 vs 1.95. FLAG NBR expansion 112 vs 150–180. FLAG EPDM expansion 160 vs 180. FLAG NBR friction 1.1 vs 2.1 (compound).

#### C3 Allowable working strain and stress (natural rubber or general)
| Limit | Value | Source |
|---|---|---|
| Static strain, usual | 10–35% | Sebeșan, IOP Conf. Ser. 564 012113 (2019) |
| Linear range | compression to 20%, shear to 35% | same |
| Repeated strain, upper bound | up to 50%, depending on nature and frequency | same |
| Repeated stress | compression 0.8–1.0 MPa; shear 0.3–0.4 MPa | same, Table 1 "after UIC" |
| Static stress, compression by hardness | 40–50 Sh 0.4–1.2; 50–60 Sh 1.0–2.5; 60–80 Sh 2.5–5.0 MPa | same, Table 2 |
| Static stress, shear | 0.3–0.5 MPa (Table 2); 1.5 MPa (Table 1) | same |
| Applied shear strain, bridge bearings | 50% or less; cyclic part of the strain multiplied by 1.75 | WSDOT memo on AASHTO, https://wsdot.wa.gov/eesc/bridge/designmemos/13-2009.htm |
| Static, Ker Wilson 1959 | shear 0.35 MPa or 70%; compression 3.5 MPa or 15% | (S) Freakley & Payne |
| Dynamic nominal strain | compression 10–15% or less; shear 40% or less | (S) WindEurope 2016 presentation 230 |
| Bond stress | compression 5.2, tension 1.0, shear 1.0 MPa (750/150/150 psi) | https://www.mecanocaucho.com/en/news/rubber-to-metal-mounts-design-en/ |
| O-ring squeeze | static 30%; moving 16% (up to 25% for small sections) | Parker O-Ring Handbook |

- IOP paper: https://iopscience.iop.org/article/10.1088/1757-899X/564/1/012113/pdf
- FLAG static shear stress: 0.3–0.5 vs 1.5 MPa inside the same paper. FLAG static shear strain: 35% vs 50% vs 70%. A limit from Lindley/MRPRA or Lord documents: not found (not reachable).

#### C4 Glass and porcelain
Read on opened pages and documents, 23 December 2026.

| Property | Float glass, annealed | Used |
|---|---|---|
| Density g/cm3 | 2.5 (Pilkington, NGA, AGC) | 2.5 |
| Young's modulus GPa | 70 (AGC), 71.7 (NGA), 72 (Pilkington) | 70 |
| Poisson | 0.2 (AGC), 0.22 (Pilkington, NGA) | 0.22 |
| Bending strength MPa | mean 41, and 19 for 8 breaking in 1000, both over 60 s (Pilkington, NGA); 45 characteristic (EN 572-1 by AGC) | 41 and 19 |
| The same, load left on | 0.585 t^(-1/16), t in hours: 6.75 MPa for 50 years, 9.43 for 3 months (Bedon and Amadio) | the rule, from 19 MPa at 60 s |
| Expansion e-6 /K | 8.3, 24–302 °C (Pilkington); 9, 20–300 °C (AGC) | 9 |
| Conductivity W/mK | 0.937 (Pilkington), 0.9–1.0 (NGA) | 0.94 |
| Specific heat J/kgK | 720 (AGC), 880 (Pilkington), 840–880 (NGA) | 720 |
| Highest temperature °C | 110; toughened 150 (Continental Trade); strain point 511 (Pilkington) | 110 |
| Sudden change K | 40 (AGC), 50 (Continental Trade) | not used |

| Property | Quartz porcelain | Used |
|---|---|---|
| Density g/cm3 | at least 2.2 (EN 60672-3, C 110 and C 111); 2.4 (Morgan C 110) | 2.4 |
| Young's modulus GPa | 60 (C 110) | 60 |
| Bending strength MPa | at least 50 unglazed, 60 glazed (C 110), 40 pressed (C 111); 70–90 (Morgan) | 40 |
| Expansion e-6 /K | 4–7, 30–600 °C (C 110, C 111); 5.3, 20–1000 °C (Morgan) | 5.3 |
| Conductivity W/mK | 1–2.5 (C 110, C 111); 1.4 at 200 °C (Morgan) | 1.4 |
| Specific heat J/kgK | 750–900 (C 110) | 825 [d] |
| Highest temperature °C | 1000 glazed, 1350 unglazed (Morgan) | 1000 |
| Poisson | nf, taken as glass | 0.22 |

- Glass: Pilkington ATS-129 (04/2025) https://www.pilkington.com/-/media/pilkington/site-content/usa/window-manufacturers/technical-bulletins/ats-129---properties-of-soda-lime-silica-float-glass.pdf ; NGA FM05-12 (2023) https://www.glass.org/sites/default/files/2023-07/FM05-12_2023_Physical_Mechanical_Properties_Typical_Soda_Lime_Float_Glass.pdf ; AGC Planibel (12/2024) https://www.agc-yourglass.com/sites/default/files/2024-12/TDS_Planibel_1224_EN.pdf ; Continental Trade information sheet, https://www.continentaltrade.com.pl/en/download/r1t3S3CU0vpHFyUT0CEAfm9XYHeQ0XUw/download-data-sheet.pdf
- Load left on: Bedon and Amadio, Structures 11 (2017) 218–228, Eq. 2 and Table 1, https://arts.units.it/bitstream/11368/2904995/4/structures.pdf
- Porcelain: EN 60672-3 as Table 36 of the Breviary Technical Ceramics, http://www.keramverband.de/brevier_engl/10/9/1/10_9_1.htm (a picture); Morgan Haldenwanger laboratory porcelain, https://www.morgantechnicalceramics.com/media/zsbcvygf/laboratory-ceramics-de.pdf (its unit column is a row out of step; read by the rows)
- Stoneware and earthenware: no sheet that could be opened, so Ploceus has no row for them. A design gives its own.
- Porcelain under a load left on: nf, so `creep` says it has no data.

### PART D: DESIGN RULES

#### D1 CNC milling
| Rule | Value | Source |
|---|---|---|
| Inside vertical corner radius | at least 1/3 of depth | Hubs; LibreTexts |
| same | at least cutter radius or 1/5 of wall height, whichever is larger; never below 1.59 mm | SendCutSend |
| same | about 130% of cutter radius | Xometry |
| Pocket depth | 4 x pocket width (Hubs); 3–5 x width (Xometry) | – |
| Depth : tool diameter | usual flute length 3–4; "deep" above 6; special tools up to 30:1, 35 cm max | Hubs |
| same | stickout about 4 x diameter for carbide, about half that for HSS | Protolabs UK |
| Largest milled depth | 50.8 mm from either side | Protolabs |
| Wall, metal | 0.8 mm usual, 0.5 mm possible (Hubs); 0.794 (Xometry); 0.51 min, 1.02 nominal (Protolabs) | – |
| Wall, plastic | 1.5 mm usual, 1.0 mm possible (Hubs); 1.5 (Xometry) | – |
| Wall height : thickness | 8:1 max; free-standing risky at 4:1; supported up to 10:1 (SendCutSend); about 3:1 (Protolabs US); about 2:1 (Protolabs UK) | – |
| Hole depth : diameter | 4 usual, 10 typical, 40 with special drills of 3 mm or more | Hubs |
| same | 8 up to 12.7 mm diameter, 4 above | SendCutSend |
| same | about 6 (holes milled, not drilled) | Protolabs |
| Deep-hole drills | "deep" from 15xD; 40xD twist; 80xD single-lip | Gühring |
| Smallest hole | 2.5 mm usual (Hubs, Xometry tool size); any size above 1 mm possible (Hubs); 1.6 mm (SendCutSend) | – |
| Smallest cutter | (S) 1 mm soft metals, 1.2 mm hard metals and plastics | Protolabs |
| Stock drill sizes, inch | .0629 .0708 .0906 .1015 .125 .1495 .185 .2008 .2211 .228 .25 .3125 .375 .4016 .437 .5 .661 | SendCutSend |
| End mill sizes, metric | (S) 3, 4, 5, 6, 8, 10, 12 (Travers 2023); 16, 20 exist as McMaster categories. Ball: 3, 6, 8, 10, 12 (SendCutSend). A full standard list (DIN 6527): not found | – |
| Floor radius | 0, 0.5 or 1 mm | Hubs |
| Undercuts | T-slot width 3–40 mm; dovetail 45° or 60°; clearance to the next wall at least 4 x undercut depth; cutter:shaft 2:1 | Hubs |
| Thread | at least 1.5 x diameter, 3 x recommended; blind hole below M6 needs 1.5 x diameter unthreaded | Hubs |

- https://www.hubs.com/knowledge-base/how-design-parts-cnc-machining/
- https://xometry.com/resources/machining/10-tips-improve-cad-cnc-design
- https://www.protolabs.com/services/cnc-machining/cnc-milling/design-guidelines/ ; https://www.protolabs.com/resources/design-tips/6-mistakes-to-avoid-when-designing-machined-parts/ ; https://www.protolabs.com/en-gb/resources/guides-and-trend-reports/cnc-machining-designing-for-speed/ ; https://www.protolabs.com/en-gb/resources/design-tips/6-ways-to-optimise-part-design-for-cnc-machining/
- https://sendcutsend.com/guidelines/cnc-machining/ ; https://guehring.com/de-en/?p=17091
- FLAG corner radius: depth/3 vs depth/5. FLAG hole depth without special drills: 4, 6, 8 and 10 x. FLAG wall height ratio: 2, 3 and 8.

#### D2 Sheet metal (T = thickness, R = inside radius)
| Rule | Value | Source |
|---|---|---|
| Inside radius | at least 1T ductile, 1.5T harder | Xometry Pro |
| same, by metal | 5052 0.5–1T; aluminium general 1–2T; cold-rolled steel 0.5–1T; 304 1–2T; copper 0.5–1T | Fictiv |
| same, 6061-T6 | 3T (the table text is scrambled in extraction; row match likely, not certain) | Fathom |
| same, 6061-T6 | 6T or more | (S), page not identified |
| Stock tool radii mm | 0.76, 1.52, 2.29, 3.05 | Protolabs |
| Smallest hole | 1T; floor 0.79 mm (Fictiv) | Protolabs, Xometry, Fictiv |
| Hole edge to bend | 2.5T + R (Xometry guide, Fictiv); 2.5T (Xometry Pro); 4T (Protolabs) | – |
| Slot to bend | 4T | Xometry Pro |
| Hole to edge | 2T (Xometry guide; Fictiv, floor 1.57 mm); 1.5T (Xometry Pro); 1.57 mm for T up to 0.91, else 3.18 mm (Protolabs) | – |
| Hole to hole | 6T | Xometry guide |
| Flange | 4T (Protolabs, Fictiv, Xometry Pro); 3T absolute minimum (Fictiv); 6T bottoming (Xometry Pro) | – |
| Bend relief | width at least 1T, length at least R + 0.5T | Xometry Pro |
| Between bends | at least 3T | Xometry Pro |

| Smallest leg at 90°, air bend, mm (Xometry Pro) | T 1 | 1.5 | 2 | 2.5 | 3 | 4 | 5 | 6 | 8 |
|---|---|---|---|---|---|---|---|---|---|
| Steel, aluminium | 6 | 8 | 9.5 | 12 | 12.5 | 18 | 23 | 30 | 43 |
| Stainless | 6 | 8 | 9.5 | 12 | 15 | 18 | 29.5 | 42 | 43 |

| Protocase press brake, T mm | Smallest bend / closest cutout mm | Smallest radius mm |
|---|---|---|
| Cold-rolled 0.91 / 1.22 / 1.52 | 5.1 | 0.9 / 0.8 / 0.8 |
| Cold-rolled 1.91 / 2.29 / 3.05 | 7.0 / 9.5 / 12.7 | 1.0 / 1.0 / 1.1 |
| 5052 1.02–1.63 / 2.06 / 2.31–2.59 / 3.26 | 5.1 / 7.0 / 9.5 / 12.7 | 0.9 / 1.0 / 1.0–1.6 / 1.0 |
| 5052 4.78 and 6.35 | 34.9 | 9.5 |
| 304 1.57 / 1.98 / 3.18 | 5.1 / 7.0 / 12.7 | 0.9 / 1.3 / 1.1 |

| K-factor, generic (METU) soft/medium/hard | R 0–1T | R 1–3T | R >3T |
|---|---|---|---|
| Air bend | 0.33/0.38/0.40 | 0.40/0.43/0.45 | 0.50 |
| Bottoming | 0.42/0.44/0.46 | 0.46/0.47/0.48 | 0.50 |
| Coining | 0.38/0.41/0.44 | 0.44/0.46/0.47 | 0.50 |

| K-factor, air bend (Xometry Pro) | 5082 | 6061 | 7075 | 304 | 316L | Mild steel |
|---|---|---|---|---|---|---|
| R up to 1T | 0.36 | 0.38 | 0.40 | 0.42 | 0.43 | 0.45 |
| R 1–3T | 0.40 | 0.42 | 0.44 | 0.46 | 0.47 | 0.48 |

- https://xometry.pro/en/?p=1993 ; Xometry guide copy: https://www.slideshare.net/slideshow/design-guidesheetmetal/237705926
- https://protolabs.com/services/sheet-metal-fabrication/design-guidelines ; https://www.protolabs.com/resources/design-tips/the-basics-of-bend-radii-in-sheet-metal/
- https://blog.fictiv.com/specifications/sheet-metal ; https://fathommfg.com/app/uploads/2025/12/Designing-for-Sheet-Metal.pdf
- https://www.protocase.com/resources/Protocase-Bend-Radii-Bend-Sizes.pdf ; https://users.metu.edu.tr/sonmez/MECH%20114/Sheet%20Metal%20Work.pdf
- FLAG hole to bend: 2.5T, 2.5T+R, 4T. FLAG hole to edge: 1.5T vs 2T. FLAG mild steel K at small R: 0.38 vs 0.45. FLAG 6061-T6 radius: 3T vs 6T. Protocase radii go below the 1T rule.

#### D3 Flat cutting
| Rule | Laser | Water jet |
|---|---|---|
| Smallest hole | 0.5T, never below 0.38 mm (SendCutSend); 0.2T, at least 0.25 mm up to T 1.9 mm (eFunda, best case); 1T (S, RapidDirect) | 1.78 mm, some stock 3.18 mm (S for the second) (SendCutSend); 1.5 mm (OMAX protocol, UC Berkeley) |
| Smallest web | 0.5T (SendCutSend); 1T (S, RapidDirect) | (S) slot at least 1.0 mm or 1T, the larger (Xometry). A web number: not found |
| Hole to edge | 2T or 3.18 mm, whichever is smaller (Xometry) | same |
| Hole to hole | 6T or 3.18 mm, whichever is smaller (Xometry) | same |
| Inside corner radius | 0.5T or 3.18 mm, whichever is smaller (Xometry); slot corner 0.75 mm (eFunda) | 0.81 mm (SendCutSend); 1.0 mm (OMAX) |
| Thickness | 0.38–19 mm | 1.0–57 mm (SendCutSend) |

CNC router: smallest hole 3.18 mm, T 3.0–12.7 mm (SendCutSend).

- https://sendcutsend.com/wp-content/uploads/2025/11/5.2.pdf ; https://sendcutsend.com/services/waterjet-cutting/ ; https://sendcutsend.com/faq/what-are-best-practices-for-minimum-geometry/
- https://www.efunda.com/processes/metal_processing/laser_cutting.cfm ; https://www.xometry.com/resources/sheet/sheet-cutting-tips/
- https://me.berkeley.edu/wp-content/uploads/2025/05/Omax-Abrasive-Jet-Machining-Protocol-2024.pdf
- FLAG laser hole: 0.2T, 0.5T, 1T. FLAG web: 0.5T vs 1T. FLAG water-jet hole: 1.5 vs 1.78 mm. FLAG water-jet radius: 0.81 vs 1.0 mm.

#### D4 Injection moulding
| Plastic | Wall mm (Protolabs) |
|---|---|
| ABS | 1.14–3.56 |
| Acetal | 0.76–3.05 |
| Acrylic | 0.64–12.7 |
| LCP | 0.76–3.05 |
| Long-fibre reinforced | 1.91–25.4 |
| Nylon | 0.76–2.92 |
| Polycarbonate | 1.02–3.81 |
| Polyester | 0.64–3.18 |
| Polyethylene | 0.76–5.08 |
| PPS | 0.51–4.57 |
| Polypropylene | 0.89–3.81 (the Protolabs tips page and Fathom say 0.64) |
| Polystyrene | 0.89–3.81 |
| Polyurethane | 2.03–19.05 |

| Rule | Value | Source |
|---|---|---|
| Draft by depth | 1° per 25 mm of depth | Protolabs |
| same | 1° for each of the first 50 mm (as printed); 50–101 mm: 3°, or 3 mm wall | Protolabs DFM PDF |
| Draft, general | 0.5° least, 2° most cases, 3° shut-offs | Protolabs |
| Draft, texture | light 3°, heavier 5° or more | Protolabs |
| Draft per texture depth | 1.5° per 0.025 mm (Stratasys); 1° per 0.025 mm (Fathom, Quickparts), added to normal draft | – |
| Rib thickness, share of wall | 40–60% (Protolabs); 50–60% (Stratasys, Quickparts); 50% (Fathom) | – |
| Rib height | up to 3 x wall (Quickparts); under 3 x rib thickness, as worded (Stratasys) | – |
| Rib draft | at least 0.5° per side (Fathom, Quickparts); 0.25–0.5° (Stratasys) | – |
| Rib base radius | 0.125 x wall (Fathom); 0.25–0.5 x wall (Quickparts) | – |
| Rib spacing | at least 2 x wall | Quickparts |
| Boss outside diameter | 2 x hole (Quickparts); 2.0–2.4 x screw or insert diameter (Fathom) | – |
| Boss wall | under 60% of wall | Stratasys, Quickparts |
| Boss base radius | at least 0.25 x wall | Stratasys |
| Boss height | under 3 x OD (Quickparts); above 5 x OD causes trouble (Fathom) | – |
| Inside corner radius | 0.5 x wall; outside = inside + wall | Stratasys; Fathom |
| Evenness of walls | (S) change up to 20% of wall, gradual. No number in the opened guides | – |

- https://www.protolabs.com/services/injection-molding/plastic-injection-molding/design-guidelines/ ; https://www.protolabs.com/resources/design-tips/injection-molding-basics/ ; https://www.protolabs.com/en-gb/resources/insight/draft/ ; https://www.protolabs.com/media/949709/dfm1-english.pdf
- https://stratasys.com/siteassets/sdm/resources/design-guidelines/injection-molding/injection_molding_design_guidelines_2017.pdf
- https://fathommfg.com/app/uploads/2025/12/Design-Guidelines-for-Injection-Molding.pdf ; https://quickparts.com/designing-for-plastics/
- Covestro and DuPont guides: not reachable (403 / not found).
- FLAG texture draft: 1° vs 1.5° per 0.025 mm. FLAG rib base radius: 0.125 vs 0.25–0.5. FLAG polypropylene minimum: 0.64 vs 0.89 mm. FLAG corner radius: Stratasys also says 1.0 x wall in its section on sharp corners.

#### D5 Casting
| Sand casting, smallest wall mm by section length (Bralla) | to 300 mm | to 1.2 m | to 3.6 m |
|---|---|---|---|
| Aluminium | 3–5 | 8 | 16 |
| Ductile iron | 5 | 13 | 19 |
| Grey iron, low strength | 3 | – | – |
| Grey iron, 138 / 207 MPa | 4 / 5 | 10 / 10 | – / 19 |
| Grey iron, 276 / 345 MPa | 6 / 10 | 13 / 16 | 25 / 25 |
| Steel | 8 | 13 | 25 |

| Rule, sand casting | Value | Source |
|---|---|---|
| Draft, outside faces, normal / high quality | hand 5°/3° wood pattern, 4°/3° aluminium; squeezer 3°/2°; automatic 2°/1° aluminium, 1.5°/0.5° iron pattern; cold cure 3°/2° wood, 2°/1° aluminium | Bralla via NPTEL |
| Draft, inside pockets | twice the outside | Bralla via NPTEL |
| Draft, other | 1° common (SFSA); (S) 2° standard, 1° least (Engineers Edge); 1–5° (slide deck) | – |
| Pocket depth | up to 1.5 x narrowest width in the lower mould half, 1 x in the upper | Bralla via NPTEL |
| Drill instead of casting | holes under 19 mm | Bralla via NPTEL |
| Inside radius | up to half the thickness of the joined section (Atlas Foundry); 3–5 mm (LibreTexts, casting in general); transition radius 1/3 of the thicker section with 15° slope (eFunda) | – |

| Rule, die casting | Aluminium A380 | Zinc (Zamak) | Source |
|---|---|---|---|
| Smallest wall mm | 1.5 (range 1.5–3.0) | 0.75 (range 0.75–2.5) | Xometry Pro |
| same | 0.89 | 0.63 | Wikipedia |
| same | – | 0.5 within 50 mm of the gate, 2 at 200 mm | Zinc Die Casting association |
| same, small parts | 0.76 (all alloys, optimised design) | 0.76 | Chicago White Metal |
| Draft, outside / inside | 1° / 2°; 3–4° at 50 mm depth (stated for aluminium) | 0.5° / 1° | Xometry Pro; Zinc association |
| same, precision (all alloys) | 0.375° / 0.75° | 0.375° / 0.75° | Chicago White Metal citing NADCA |
| same, minimum | 0.6° | 0.3° | Wikipedia |
| Inside radius | 0.5 x wall + 0.25 mm, at least 0.75 mm | 1.6 mm common, 0.4 mm least | Xometry Pro; Zinc association |
| Cored hole, smallest / depth | 1.5 mm / 4:1 | 1.0 mm / 5:1 | Xometry Pro |
| Rib thickness | 0.5–0.7 x wall | same | Xometry Pro |

Permanent-mould aluminium (Batesville): wall at least 4.6 mm; radius at least 0.76 mm; draft by draw 0–3.2 mm 10°, to 12.7 mm 7°, to 25 mm 5°, to 127 mm 3°, to 305 mm 2°.

- Bralla, Design for Manufacturability Handbook, reproduced by NPTEL: https://archive.nptel.ac.in/content/storage2/courses/107103012/module2/lec1.pdf
- https://www.sfsa.org/tutorials/cs1_text/Castings_07.html ; https://www.atlasfdry.com/casting-design7.htm ; https://www.efunda.com/processes/metal_processing/sand_casting_design.cfm ; slide deck https://fr.slideshare.net/slideshow/casting-process/33926415
- LibreTexts: https://eng.libretexts.org/Courses/Northeast_Wisconsin_Technical_College/Design_for_Various_Manufacturing_Methods/02:_DFM_Guidelines_for_Specific_Manufacturing_Processes
- https://xometry.pro/en/?p=2012 ; https://xometry.pro/en-uk/?p=11500 ; https://diecasting-es.zinc.org/?p=263 ; https://en.wikipedia.org/wiki/Die_casting
- Chicago White Metal: https://www.globalspec.com/ChicagoWhiteMetalCasting/REF/CWMDieCastingDesignandSpecificationGuide.pdf
- https://batesvilleproducts.com/wp-content/uploads/2024/01/Design-Guide-for-permanent-mold-aluminum-casting.pdf
- NADCA standard itself: not opened.
- FLAG aluminium die-cast wall: 0.76, 0.89, 1.5 mm. FLAG zinc wall: 0.5, 0.63, 0.75 mm. FLAG die-cast draft: 0.375–0.6° vs 1–2°. FLAG sand grey-iron wall: 3–5 mm (Bralla) vs 7 mm for parts up to 500 mm (https://www.slideshare.net/Vijay1598/design-consideration-in-casting) vs 6.4–9.5 mm for all ferrous (slide deck). FLAG die-cast inside radius: 0.5 x wall + 0.25 mm vs 1.5 x wall (Geometric DFM Guidebook, https://cdn.dfmpro.com/wp-content/uploads/2015/08/DFM-Guidebook-Casting-Design-Guidelines-Issue-II.pdf).
