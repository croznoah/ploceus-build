# Where the material numbers come from

The numbers in `crates/ploceus-sim/src/stock.rs` and the limits in `crates/ploceus-eval/src/making/rules.rs`, with the pages they were read from and where those pages disagree. Collected in December 2026. Marks: `[s]` or `(S)` was seen only in a search result, `[c]` or `[chart]` was read off a printed graph, `[d]` or `(D)` was worked out from the source's figures, `nf` was not found.

The last four sections were read later than the rest, and count where they disagree with it: they replaced
most of what is marked `[s]` or `(S)` above. The table is not a copy of this: strengths are averages of what was measured or what is typical, not the least a standard guarantees (S235 and S355 keep the yield in their names), and each row's `sources` says which one it follows. Photopolymer resin is Formlabs' Clear Resin V5 data sheet, cured for 15 minutes at 60 °C.

## Aluminium, steel and stainless steel

Conventions
- YS/UTS/A are written "min / typ": the standard's minimum, then the typical value.
- "[s]" means I saw the figure only as text in a search result, not on an opened page.
- "[chart]" means I read it off a printed graph, about ±3%.
- "nf" means not found.
- Fatigue is fully reversed (R=-1) unless stated.
- Aluminium 6061, 2024, 7075 and magnesium AZ31B follow what smooth bars bore pulled to and fro, not the figure in this table: MIL-HDBK-5J, figures 3.6.2.2.8, 3.2.3.1.8(e), 3.7.6.1.8(a) and 4.2.1.4.8(a). A line from the table's figure at 5e8 loads (a bar bent as it turns) up to the strength gave them up to 43% too much at 1e5 to 1e7. The other aluminium alloys have three quarters of their figure, as 6061 bore. Checked against NACA TN 2389 (https://ntrs.nasa.gov/citations/19930083340).
- Stainless 304 and 316 and cast A356 follow bars pulled to and fro as well. 304: NASA TN D-7532 (A. J. Nachtigall 1974), a bar of 572 MPa brought down to this row's strength; its 241 MPa in the table belongs to a stronger bar. Checked against Colin, Fatemi and Taheri, J. Mater. Sci. 46 (2011) 145. 316: 184 MPa at 1e7, and Jacquelin, Hourlier and Pineau at fewer loads. A356: the weakest castings of Schaefer, of Odegard and Pedersen, and of Bai et al. (2022). The points are collected at https://fde.uwaterloo.ca/Fde/Materials/dindex.html.
- Looked at there and left as they are: phosphor bronze C510 and ductile iron, which bore as much as this table gives or more (a few iron bars 12% less at 7000 loads).
- Brass C360 is left as it is too. The same kind of brass with lead bore more, brought to this row's strength and polished: 210 MPa to and fro at 2e6 (JIS C3604 pulled from a tenth, Masuda et al., Materials 15 (2022) 7488, https://pmc.ncbi.nlm.nih.gov/articles/PMC9658845/; its mean pull taken off by Goodman's line) where the row has 189, and 251 at 1e7 (CuZn39Pb3 bent as it turns, Applied Sciences 16 (2026) 5557, https://www.mdpi.com/2076-3417/16/11/5557) where it has 166. Brasses without lead, C430 half hard and C260 hard, bore 15 to 30% less than the row would give them by their strength: this row is not for them.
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
  - Fatigue 240 at 2e7, pulled to and fro (Gorash and others, Strain 61 (2025) e70003, https://strathprints.strath.ac.uk/92334/), not Granta's 200, which is the lower edge of what it collects.
- S235 and S355, strength: the mean of 5,493 and 562 tests of S235 (422 and 404 MPa) and 1,089 of S355 (566), J. Constr. Steel Res. 60 (2004) 795, tables 1, 3 and 5, https://www.fce.vutbr.cz/STM/kala.z/Kala/JCSR2004.pdf. Their yields average 285 and 394; the rows keep the 235 and 355 of their names. Welds are judged by EN 1993, which asks for the least the grade is sold with: 360 and 470.
- S235's fatigue is 0.38 of its strength, 160 MPa at 1e7. SM41B, a steel of 423 MPa, bears 163 (Susmel, ECF16, table 1).
  - Bend 1.7 vs 1.5 (AISI, A572-50 plate).
- 1018: YS 370 (MatWeb) vs 310–379 (Castle); A 15 vs 16–36.
- 6082-T6: the row takes what was measured and not the standard's least. Some 6,000 extrusions average 303 to 309 MPa of yield and 330 to 335 of strength, scattering by 5 to 7% (Appl. Sci. 11 (2021) 4485, tables 2 and 4, https://www.mdpi.com/2076-3417/11/10/4485). Plates hold less: 288 / 317 (the same paper, four tests), 265 / 306 (Thin-Walled Struct. 224 (2026) 114686), 243 / 306 (J. Phys. Conf. Ser. 2390 (2022) 012101).
- 4140, hardened and tempered to 269–331 HB: tensile 1000, the middle of voestalpine's range. Yield 850: measured, 801 to 831 at 963 to 973 MPa (cast 42CrMo4, OTEH 2024), 834 at 940 (Springer, only in a search result [s]), a supplier's 903 at 1055 [s]. This row rests on less than the others.
- Ti-6Al-4V, annealed: 910 / 990, the mean of six published figures for bar and plate: 885 / 985 (TIMET, typical rod), 930 / 995, 966 / 1063 and 860 / 935 (gathered in J. Manuf. Mater. Process. 10 (2026) 531, table 2), 953 / 979 [s] and 913 / 1035 [s].
- 430 stays at 310 / 483. Three tests on cold rolled sheet of the weaker of the producers gave 311 / 458 (Cashell and Baddoo, table 3, https://bura.brunel.ac.uk/bitstream/2438/9834/1/Fulltext.pdf), and producers' own averages for ferritic sheet are 331 to 358 / 493 to 512 (Afshan and others, tables 1 and 2, https://spiral.imperial.ac.uk/entities/publication/6fa4aabc-bf44-4e9d-80ec-a6b04b8613a4). Two Brazilian sheets held 259 and 275.
- 1045:
  - YS 510 (min) vs 585 [s, WinSteel, <20 mm]; A 8 vs 12 [s] vs 16 (Alro).
  - AZoM's 310/565 matches a hot-rolled condition, not cold drawn.
  - Normalised: 300 / 570–700 / 14 (voestalpine).
- 4140 fatigue: 520 (Swiss Steel, at Rm 1130, stronger than this row) vs 414 (weak trade source).
- 4140 and 430 fatigue, changed 2026-12-30: NRIM Special Report 93-02 (S. Nishijima, tables A3, read by eye; https://mdr.nims.go.jp/filesets/d791e182-a91a-4308-8a33-237c10063c16/download) has mean curves, half of the bars lasting longer. SCM440 tempered at 600 °C, 15 batches of 1047 MPa: 553 MPa bent as it turns and 568 pulled to and fro, 0.53 and 0.54 of its strength (this row had 0.46). SUS430 annealed, nine batches of 494 MPa: 302 and 300, 0.61 of it (this row had 0.35, the least a maker's rule of thumb gives). Two other tests agree on 430: 323 of 519 MPa for a close grade, and sheet pulled from a tenth, about 0.6 by Goodman's line. Pulled from nothing the same bars held 222 (430) and 447 MPa (SCM440) each way, a fifth more than Goodman's line gives, so parts that are only ever pulled are still judged on the safe side. S45C has 0.52 tempered; our 1045 is cold drawn and stays. SUS304 has 0.37 where our row has 0.34 by another test, and stays.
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
  - Fatigue: a third of the strength at 1e7 (Wieland), which is also what strip of 300 MPa, 21% cold drawn, bore from 6e6 to 1e8: 100 MPa; it bore about 200 at 1e5 and 140 at 1e6 (Copper Data Sheet A6; both in Metals 14 (2024) 464, table 1 and figure 11, https://doi.org/10.3390/met14040464). The row has 97 at 1e7, 124 at 1e6, 159 at 1e5 and 76 at 1e8. It had 111 at 1e7 before, from the 90 at 1e8 of the table above.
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

- Means, plain birch plywood of the same maker, 30 mm, bent on edge at 65% humidity: 69.9 MPa at 0°, 33.3 at 45°, 66.4 at 90°; E 9.3, 2.0, 8.4 GPa (Table 2, https://link.springer.com/article/10.1007/s00107-023-02014-6). Since 2026-12-31 a sheet of plywood has two ways, along its straight edges and square to them, and its own shear between them: G 620 MPa (mean) and 9.5 MPa (characteristic) of the handbook. That gives 2.2 GPa at 45°. The 45° bars broke at 33 MPa, so about 16 MPa of shear at their edge: 9.5 is on the safe side until the mean of a panel shear test is found (Construction and Building Materials 340 (2022) 127852 has one, not open).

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

- Used since 2026-12-31: means of the eight mills (table 12-6): bending 33.0 MPa, E 3,670 MPa, internal bond 1.07 MPa; screws 1,835 N in the face, 1,430 N in the edge. The table's minimums are no longer used.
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

## Tool steels, ductile iron, 3003, toughened and borosilicate glass, alumina

Every number below was read on an opened page or document. "nf" = not found on anything opened.
"Graph" = read by eye off a printed curve, so approximate. "Calc" = arithmetic done here from values that were read.
Unit conversions from US units are done here.

Source keys
- ARNE: "Uddeholm Arne", ed. 11, 04.2019 - https://uddeholm.com/app/uploads/sites/240/2024/05/Tech-Uddeholm-Arne-EN.pdf
- SVK: "Uddeholm Sverker 21", ed. 13, 04.2019 - https://uddeholm.com/app/uploads/sites/247/2024/09/Tech-Uddeholm-Sverker-21-EN.pdf
- RIG: "Uddeholm Rigor", ed. 10, 04.2019 - https://uddeholm.com/app/uploads/sites/247/2024/09/Tech-Uddeholm-Rigor-EN.pdf
- IND-O1: Industeel DS-TOOL-01-2510, 07/2023 - https://industeel.arcelormittal.com/fichier/ds-tool-o1-2510
- IND-D2: Industeel DS-TOOL 2379, 03/2022 - https://industeel.arcelormittal.com/fichier/ds-tool-2379/
- HUD: Hudson Tool Steel - https://hudsontoolsteel.com/technical-data/steelO1 , /steelD2 , /steelA2
- CAR: "CarTech O1" - https://www.carpentertechnology.com/hubfs/7407324/Material%20Saftey%20Data%20Sheets/O1.pdf
- SBSM: "D2 Technical Data" - https://sb-specialty-metals.com/wp-content/uploads/2022/05/Data-Sheet-D2-SBSM-R1-1.pdf
- EFU: eFunda "AISI O1" (generic) - https://www.efunda.com/materials/alloys/tool_steels/show_tool.cfm?ID=AISI_O1&show_prop=all&Page_Title=AISI+O1
- SOHAR: Sohar et al., "Fatigue behavior of high-chromium alloyed cold work tool steel in the gigacycle regime", ECF17, 2008 - https://gruppofrattura.it/ocs/index.php/esis/ECF17/paper/download/6619/3227
- EN1563: "DIN EN 1563:2012-03" English translation (third-party copy) - https://asremavad.com/wp-content/uploads/2019/01/DIN-EN-1563-2012-ductile.pdf
- DB: "65-45-12 Ductile Iron", Dura-Bar 0319 - https://www.dura-bar.com/getmedia/3431379c-c710-473b-a03a-ebe74ab51c9d/65-45-12-ductile-iron-0319.pdf
- PEN: Penticton Foundry "Ductile Iron Data Sheet ASTM A536 65-45-12" - https://www.pentictonfoundry.com/news/ductile-iron-data-sheet-astm-a536-65-45-12/
- A395: ASTM A395/A395M-99e1 scope page - https://store.astm.org/a0395_a0395m-99e01.html
- AZO: AZoM ductile iron, all grades - https://www.azom.com/properties.aspx?ArticleID=797
- CLI: Clinton Aluminum "Aluminum 3003-H14" (a MatWeb print carrying Aluminum Association typical values, marked "not for design") - https://www.clintonaluminum.com/wp-content/uploads/2014/08/Aluminum-3003.pdf
- ATL: Atlas Steels "Aluminium Alloy 3003 Data Sheet", 24/06/2021 - https://atlassteels.com.au/wp-content/uploads/2021/08/Aluminium-Alloy-3003-Data-Sheet-24-06-21.pdf
- AWM: Austral Wright Metals "Aluminium Alloy 3003" - https://www.australwright.com.au/technical-data/alloys/aluminium/aluminium-alloy-3003/
- ATS: Pilkington ATS-129, 04/2025 - https://www.pilkington.com/-/media/pilkington/site-content/usa/window-manufacturers/technical-bulletins/ats-129---properties-of-soda-lime-silica-float-glass.pdf
- NGA: NGA FM05-12 (2023) - https://www.glass.org/sites/default/files/2023-07/FM05-12_2023_Physical_Mechanical_Properties_Typical_Soda_Lime_Float_Glass.pdf
- PTG: "Pilkington T glass", Feb 2008 - https://www.specifiedby.com/pilkington/pilkington-toughened-glass/Pilkington_Toughened-Glass_Technical_Datasheet.pdf
- GH: "Background Report Glass - Part 1: Design value bending strength" - https://www.greenhousecodes.com/downloads/Background%20Glass%20-%20Part-1%20-%20Design%20value%20bending%20strength.pdf
- BED: Bedon & Amadio, Am. J. Eng. Appl. Sci. 10(1), 2017 - https://arts.units.it/retrieve/e2913fdb-37a4-f688-e053-3705fe0a67e0/ajeas_uls.pdf
- MDPI: "From Melt to Structure...", Buildings 16(3) 506 - https://www.mdpi.com/2075-5309/16/3/506
- GFE: Glass for Europe, "Flat Soda Lime Silicate Glass ... under REACH", 2015 - https://belglas.com/wp-content/uploads/2017/09/float-glass.pdf
- BF: SCHOTT "BOROFLOAT 33" brochure - https://valleydesign.com/wp-content/uploads/2023/11/schott-borofloat-33.pdf
- BFW: SCHOTT BOROFLOAT technical details page - https://www.schott.com/en-gb/products/borofloat/technical-details
- BFM: SCHOTT "BOROFLOAT 33 - Mechanische Eigenschaften" - https://media.schott.com/api/public/content/fc404ab40c984d77a2a3d2a19d2b86d7
- DUR: SCHOTT "DURAN Technical Data", 02/2026 - https://media.schott.com/api/public/content/d43d3a52c79d4b10a2f358d9c097e77b
- COO: CoorsTek "Ceramic Properties Standard", 8510-1042 Rev J, 2008 - https://psec.uchicago.edu/ceramics/CoorsTek%208510-1042_Ceramic_Material_Properties.pdf
- KYO: Kyocera "Characteristics of Fine Ceramics" - https://global.kyocera.com/prdct/fc/product/pdf/material.pdf
- CER: CeramTec "Advanced Ceramics for Electronic Applications" - https://configure.ceramtec-group.com/assets/substrates/configurator/Datasheet_Advanced_Ceramics_Electronics.pdf
- NIS: NIST property summary, sintered alumina - https://srdata.nist.gov/CeramicDataPortal/Pds/Scdaos
- NAS: NASA/TM-2000-210206, 96 wt% alumina - https://ntrs.nasa.gov/api/citations/20000085867/downloads/20000085867.pdf
- RIT: Ritchie et al., "Cyclic Fatigue of Ceramics: A Fracture Mechanics Approach to Subcritical Crack Growth and Life Prediction", J. Ceram. Soc. Japan 99, 1991 - https://www2.lbl.gov/ritchie/Library/PDF/1991_Ritchie_JCeramicsSocJapan_AFractureMechanicsApproach.pdf

#### 1. Tool steel O1 / 1.2510, about 60 HRC

| Property | Value | Conditions | Source, place |
|---|---|---|---|
| Density | 7.80 g/cm3 | 20 C, hardened and tempered to 62 HRC | ARNE p3 Physical data (HUD 7.833; CAR 7.83) |
| Young's modulus | 190 GPa (185 at 200 C, 170 at 400 C) | 62 HRC | ARNE p3. HUD 214, CAR p2 214, IND-O1 p1 210 |
| Poisson | 0.27-0.30 | 25 C, generic, no treatment stated | EFU |
| Compressive yield Rc0.2 | 2150 MPa | 60 HRC, approximate (62 HRC: 2200; 55: 1800; 50: 1350) | ARNE p3 Compressive strength |
| Compressive strength Rm | 2700 MPa | 60 HRC, approximate | ARNE p3 |
| Tensile yield / tensile strength | nf | | |
| Bending strength | nf | | |
| Elongation | nf | | |
| Thermal conductivity | 32 W/mK (33 at 200 C, 34 at 400 C) | 20 C, 62 HRC | ARNE p3 (IND-O1 30 at 100 C) |
| Specific heat | 460 J/kgK | 20 C | ARNE p3 |
| Expansion | 11.7e-6/K | 20-200 C, 62 HRC (11.4 for 20-400) | ARNE p3 (IND-O1: 11.5 20-100, 12.0 20-200) |
| Fatigue strength | nf | no measured value with a load ratio | |
| Highest working temperature | about 250 C | tempering temperature giving 60 HRC. Graph: about 250 C when hardened from 820 C, about 200 C from 790 C; lowest temper 180 C | ARNE p4 Tempering graph; IND-O1 p2 curve also 60 HRC at 250 C |

Disagree >10%: modulus 190 (ARNE) against 214 (HUD, CAR) and 210 (IND-O1).

#### 2. Tool steel D2 / 1.2379, about 60 HRC

| Property | Value | Conditions | Source, place |
|---|---|---|---|
| Density | 7.70 g/cm3 | 20 C, 62 HRC | SVK p3 (HUD 7.695; SBSM 7.75; IND-D2 7.8) |
| Young's modulus | 210 GPa (200 at 200 C, 180 at 400 C) | 62 HRC | SVK p3 (IND-D2 205; HUD, SBSM 207; SOHAR 206-210 dynamic) |
| Poisson | nf | D2 page failed to open; EFU gives 0.27-0.30 for O1 only | |
| Compressive yield Rc0.2 | 2150 MPa | 60 HRC, approximate (62: 2200; 55: 1900; 50: 1650) | SVK p3 |
| Compressive strength | 2190 MPa | 60 HRC, typical, "compression strength" with no offset stated | IND-D2 p1 |
| Tensile yield / tensile strength | nf | | |
| Bending strength (transverse rupture) | 3600 +/-300 MPa at 58 +/-2 HRC; 3900 +/-300 at 59 +/-1 HRC | along the bar's rolling direction | SOHAR p4 (830) Table 2 |
| Bending strength, across the bar | 1900-2000 +/-100 MPa | 58 +/-1 HRC, perpendicular to rolling direction | SOHAR Table 2 |
| Elongation | nf | | |
| Thermal conductivity | 20 W/mK (21 at 200 C, 23 at 400 C) | 20 C, 62 HRC | SVK p3 (IND-D2 18) |
| Specific heat | 460 J/kgK | 20 C | SVK p3, IND-D2 p2 |
| Expansion | 12.3e-6/K | 20-200 C, tempered low (tempered high: 11.2 for 20-200, 12 for 20-400) | SVK p3 (IND-D2 11.96 for 20-200) |
| Fatigue strength, along rolling | about 650 MPa at 1e7; 400 MPa at 1e10 (run-outs) | R = -1, push-pull, 20 kHz, 58-59 HRC, polished, low surface stress. Graph | SOHAR p5 (831) Fig. 2 |
| Fatigue strength, across rolling | about 470 MPa at 1e7; about 250 MPa at 1e10 | as above. Graph | SOHAR Fig. 2 |
| Fatigue limit | none reached | "steadily decreasing" curves | SOHAR p5 |
| Highest working temperature | about 225-260 C, or about 490 C if tempered at the secondary peak | temper giving 60 HRC. Graph: hardened from 1020 C, 60 HRC at about 225 C and again near 490 C, 59 between. SBSM table: 1850 F harden, 500 F (260 C) temper = 60 HRC; 400 F = 61 | SVK p4 Tempering graph; SBSM p1 (HUD: 260-288 C = 58-60 HRC) |

Disagree >10%: conductivity 20 (SVK) against 18 (IND-D2), 11%. Along/across the bar differs by nearly 2 to 1 in bending: a real effect, not a source conflict.

#### 3. Tool steel A2 / 1.2363, about 60 HRC

| Property | Value | Conditions | Source, place |
|---|---|---|---|
| Density | 7.75 g/cm3 | 20 C, 62 HRC | RIG p4 (HUD 7.861) |
| Young's modulus | 190 GPa (185 at 200 C, 170 at 400 C) | 62 HRC | RIG p4 (HUD 207) |
| Poisson | nf | | |
| Compressive yield Rc0.2 | 2150 MPa | 60 HRC, approximate (62: 2200; 55: 1800; 50: 1350) | RIG p4 |
| Tensile yield, tensile, bending strength, elongation | nf | | |
| Thermal conductivity | 26 W/mK (27 at 200 C, 28.5 at 400 C) | 20 C | RIG p4 |
| Specific heat | 460 J/kgK | 20 C | RIG p4 |
| Expansion | 11.6e-6/K | 20-200 C (11.3 for 20-400) | RIG p4 |
| Fatigue strength | nf | | |
| Highest working temperature | about 200-250 C | temper giving 60 HRC. Graph: about 200 C hardened from 925 C, about 250 C from 980 C | RIG p5 Tempering graph |

#### 4. Ductile iron 65-45-12 / EN-GJS-450-10

| Property | Value | Conditions | Source, place |
|---|---|---|---|
| Density | 7.1 g/cm3 | room temperature | EN1563 PDF p37 (printed 33) Table E.1; PEN 7.1 |
| Young's modulus | 169 GPa | tension and compression | EN1563 Table E.1 |
| Poisson | 0.275 | | EN1563 Table E.1 |
| Yield (0.2% proof) | 310 MPa min | GJS-450-10, wall up to 30 mm. 65-45-12: 45 ksi min = 310 | EN1563 PDF p13; DB p2 |
| Tensile strength | 450 MPa min | as above. 65-45-12: 65 ksi min = 448 | EN1563 PDF p13; DB p2 |
| Elongation | 10% min (GJS-450-10); 12% min (65-45-12, 9% for bars under 2 in) | | EN1563 PDF p13; DB p2 |
| Compression strength | 700 MPa | typical | EN1563 Table E.1 |
| Thermal conductivity | 36.2 W/mK | at 300 C | EN1563 Table E.1 (PEN 36, ferritic, temperature not given) |
| Specific heat | 515 J/kgK mean 20-500 C; 461 at 21 C | | EN1563 Table E.1; PEN |
| Expansion | 12.5e-6/K 20-400 C; 11.5e-6/K 20-100 C | | EN1563 Table E.1; PEN |
| Fatigue limit | 210 MPa smooth; 128 MPa notched (45 deg V, 0.25 mm radius) | rotating bending (so R = -1), 10.6 mm dia, "according to Wohler"; cycle count not stated in the table | EN1563 Table E.1 |
| Highest working temperature | 232 C (450 F) | ASTM A395 pressure castings: all grades (which include 65-45-15) to 450 F; only 60-40-18 to 650 F (343 C) | A395 scope |

Disagree >10%: specific heat 461 / 515 (different temperature range). Compressive strength 700 (EN1563) against 2960 MPa / 429 ksi (PEN): PEN's looks wrong; not to be used. AZO (all grades) gives 623-723 K (350-450 C) service, 180-330 MPa endurance.
ductile.org's old Section 3 pages are gone (404) and the PDF copy of the handbook was too large to open, so the handbook is not used.

#### 5. Aluminium 3003-H14

| Property | Value | Conditions | Source, place |
|---|---|---|---|
| Density | 2.73 g/cm3 | | ATL p2 Physical properties; AWM |
| Young's modulus | 68.9 GPa | mean of tension and compression | CLI p2; AWM 68.9; ATL 69 |
| Poisson | 0.33 | 20 C | CLI p2; AWM |
| Yield | 145 MPa typical; 115 MPa min | 0.2% proof; min to ASTM B209M | CLI p1; ATL p2 |
| Tensile strength | 150 MPa typical at 25 C; 140-180 specified | | CLI p1; ATL p2 |
| Elongation | 8% typical at 1.59 mm; specified min 3% (0.64-1.20 mm), 5% (1.21-6.30 mm), 8% (6.31 mm up) | 50 mm gauge for the specified values | CLI p2; ATL p2 |
| Thermal conductivity | 159 W/mK | AA typical at 25 C, H14 | CLI p2 |
| Specific heat | 893 J/kgK | | CLI p2 |
| Expansion | 23.2e-6/K | 20-100 C | CLI p2; ATL p2 (AWM 21.5) |
| Fatigue strength | 62.1 MPa | 5e8 cycles, completely reversed (R = -1), R.R. Moore | CLI p1-2 |
| Highest working temperature | 200 C, with strength loss | AS1210 / AS4041 allow pressure service to 200 C. H14 yield falls 145 (25 C), 130 (100 C), 62 (200 C), 17 (300 C); tensile 150, 145, 96 at 25, 100, 200 C | AWM; CLI p1 |
| Min. bend radius (90 deg) | 0t at 0.4, 0.8, 1.6 mm; 1t at 3.2 and 4.8; 1.5t at 6; 2t at 10; 2.5t at 12 mm | recommended, not guaranteed; at 90 deg to rolling | ATL p3 Bending Radii (AWM the same to 3.2 mm) |

Disagree >10%: conductivity 159 (CLI, H14) against 193 (ATL, AWM: no temper stated). Use 159 for H14.

#### 6. Toughened (thermally tempered) soda-lime glass

| Property | Value | Conditions | Source, place |
|---|---|---|---|
| Density | 2.50 g/cm3 | | ATS p2; NGA p2; GFE p8 |
| Young's modulus | 72 GPa | | ATS p1 (NGA 71.7; GFE 70) |
| Poisson | 0.22 | | ATS p1; NGA p1 |
| Yield, elongation | none | brittle: elastic until it fractures | NGA p1 |
| Bending strength, mean | 165 MPa | CONFIRMED. Fully tempered, 50% breakage, 60 s load, weathered glass, surface not edge | ATS p1 (NGA p2: 166) |
| Bending strength, design | 77 MPa | CONFIRMED. 0.8% breakage (8 in 1000), 60 s load | ATS p1; NGA p2 |
| Bending strength, characteristic | 120 MPa (annealed 45) | EN 12150-1 value as quoted in these reports; 5% fractile | GH p6; MDPI Table 5; BED p4 |
| Compressive strength | nf | | |
| Thermal conductivity | 0.937 W/mK | 24 C | ATS p2 (NGA 0.9-1.0; GFE 1) |
| Specific heat | 880 J/kgK | 24 C | ATS p2 (NGA 840-880) |
| Expansion | 8.3e-6/K | 24-302 C (75-575 F) | ATS p2; NGA p1 |
| Fatigue strength | nf | no cyclic value opened; use the load-duration rule | |
| Highest working temperature | 250 C continuous; 200 C temperature difference | mechanical properties unchanged in continuous service to 250 C | PTG p3 Thermal durability |

Load duration rule, FprEN 16612:2019 8.2 as printed in GH p6:

    fg,d = kmod * ksp * fg,k / gM,A + kv * (fb,k - fg,k) / gM,v
    fg,k = 45, fb,k = 120 N/mm2, gM,A = 1.8, gM,v = 1.2, ksp = kv = 1 (float, horizontal toughening)
    kmod = 0.663 * t^(-1/16), t in hours   (GH p10)
    kmod: permanent 0.29, snow 0.45, wind 0.74 (GH p6); 3 s 1.00, 30 s 0.89, 30 min 0.69, 1 week 0.45 (MDPI Table 6)

- kmod acts only on the annealed part. The part from toughening does not fade with time (GH p6-7; MDPI eq. 2; BED p3-4).
- Calc, design values: 3 s 87.5 MPa; permanent 69.8 MPa. Without the partial factors: 120 falls to 88 MPa, i.e. x0.73 for a permanent load, against x0.29 for annealed.
- Other rules: DIN 18008 uses no kmod for toughened glass, fk/1.5 (GH p8). EN 13031-1 (greenhouses) puts kmod on the whole 120/1.8, permanent 0.32 (GH p6), and GH says this performs very poorly for prestressed glass. CNR-DT 201 uses 0.585 t^(-1/16), permanent 0.26 (BED p4 eq. 4; GH p7, p10).
- ASTM E1300's factors: nf (no copy opened).

Disagree >10%: specific heat 880 (ATS) against 720 (GFE p8); kmod coefficient 0.663 against 0.585 (two different standards).

#### 7. Borosilicate glass 3.3 (BOROFLOAT 33, DURAN)

| Property | Value | Conditions | Source, place |
|---|---|---|---|
| Density | 2.23 g/cm3 | 25 C | BFW; BFM p1; DUR p1 (BF p12 prints 2.2) |
| Young's modulus | 64 GPa (BOROFLOAT), 63 (DURAN) | DIN 13316 | BF p12; BFW; DUR p1 |
| Poisson | 0.2 | | BF p12; DUR p1 |
| Yield, elongation | nf | glass "does not flow plastically, breaks without warning" (BFM, translated) | BFM p1 |
| Bending strength, in use | 25 MPa | surface pre-damaged with 220 grit, after DIN 52292-1 | BF p12; BFM p1 |
| Bending strength, new float surface | 150 MPa typical | EN ISO 1288-5, 2.75 mm thick | BFM p1 |
| Compressive strength | nf | | |
| Thermal conductivity | 1.2 W/mK | 90 C | BF p12; BFW; DUR |
| Specific heat | 830 J/kgK | 20-100 C | BF p12; BFW |
| Expansion | 3.25e-6/K (BOROFLOAT), 3.3 (DURAN) | 20-300 C, ISO 7991 | BF p12; DUR p1 |
| Fatigue strength | nf | | |
| Highest working temperature | 450 C for 10 h or more; 500 C under 10 h | only within RTG limits: 110 K (<1 h), 90 K (1-100 h), 80 K (>100 h); sudden cooling 175 K up to 3.8 mm, 160 K at 5-5.5, 150 K at 6.5-15 | BF p15; BFW |

BF pages are its printed numbers. No conflict over 10% once surface condition is matched; 25 and 150 MPa are different surfaces. Use 25.

#### 8. Alumina 96%

| Property | Value | Conditions | Source, place |
|---|---|---|---|
| Density | 3.72 g/cm3 | ASTM C20 | COO AD-96 (KYO AO476O 3.7; CER 708S min 3.73; NAS 3.65) |
| Young's modulus | 303 GPa | 20 C, ASTM C848 | COO (KYO 320; NAS 302) |
| Poisson | 0.21 | 20 C | COO (KYO 0.23; NAS 0.24) |
| Yield, elongation | nf | brittle; not listed | |
| Bending strength | 358 MPa | 20 C, ASTM F417 | COO (KYO 350, 3-point, JIS R1601; CER min 450 tape-cast 0.63 mm / min 300 dry-pressed, double ring; NAS 295 inert, 4-point 20/40 mm) |
| Tensile strength | 221 MPa | 25 C, ACMA #4 | COO |
| Compressive strength | 2068 MPa | 20 C, ASTM C773 | COO (KYO 2992) |
| Thermal conductivity | 24.7 W/mK | 20 C | COO (KYO 24; CER 22) |
| Specific heat | 880 J/kgK at 100 C; 780 (KYO, temperature not stated) | | COO; KYO |
| Expansion | 8.2e-6/K 25-1000 C; 7.2 for 40-400 C; 7.9 for 40-800 C | | COO; KYO |
| Fatigue strength | nf as a strength; crack-growth exponent n = 41 (range 35-47) | constant stress-rate tests in room-temperature water | NAS p3 Summary, p12 Table II |
| Highest working temperature | 1700 C | no-load condition | COO |

COO is a one-page chart; KYO is the table on printed p4-5; CER is p2; NAS properties are PDF p4 Table I.
Disagree >10%: compressive 2068 / 2992; bending 295-450 by method and maker; specific heat 880 / 780; conductivity 24.7 / 22; Poisson 0.21 / 0.24.

#### 9. Alumina 99.5%

| Property | Value | Conditions | Source, place |
|---|---|---|---|
| Density | 3.90 g/cm3 | | COO AD-995; KYO AO479S 3.9 (NIS 3.984, at least 98% dense) |
| Young's modulus | 370 GPa | 20 C | COO; KYO (NIS 416 +/-30) |
| Poisson | 0.22 | 20 C | COO (KYO 0.23; NIS 0.231) |
| Yield, elongation | nf | brittle; not listed | |
| Bending strength | 379 MPa | 20 C, ASTM F417 | COO (KYO 400, 3-point; NIS 380 +/-50) |
| Tensile strength | 262 MPa | 25 C | COO (NIS 267 +/-30) |
| Compressive strength | 2600 MPa | 20 C | COO (KYO 2350; NIS 3000 +/-500) |
| Thermal conductivity | 30 W/mK | 20 C | COO (KYO 32; NIS 33) |
| Specific heat | 880 J/kgK at 100 C; 755 at 20 C | | COO; NIS (KYO 780) |
| Expansion | 8.2e-6/K 25-1000 C; 7.2 for 40-400 C; 8.0 for 40-800 C | | COO; KYO (NIS 4.6 at 20 C) |
| Fatigue strength | nf for this grade. Nearest: about 79 MPa max stress survived about 1e6 s at 10 Hz (calc: 1e7 cycles), about 0.45 of that alumina's bending strength of about 180 MPa | R = 0, 4-point bend, room temperature; purity not stated and much weaker than AD-995. Graph | RIT p1048 Fig. 2(a) |
| Highest working temperature | 1750 C | no-load condition (NIS bending strength is down to 130 MPa at 1500 C) | COO; NIS |

Disagree >10%: modulus 370 / 416; compressive 2350 / 2600 / 3000; specific heat 880 / 755-780 (temperature).

General rule for ceramics (RIT p1047 abstract, a review of several ceramics, not an alumina test): S/N curves of un-notched ceramics give a 1e8-cycle fatigue limit at R = -1 that approaches about 50% of the single-cycle tensile or bending strength (repeated in the closing section), and tension-compression often gives shorter lives than tension-tension.

#### Not found, overall
- Tool steels: tensile yield, tensile strength, elongation (all three); bending and fatigue for O1 and A2; Poisson for D2 and A2.
- Glass: compressive strength, any cyclic fatigue strength.
- Alumina: a fatigue strength for either grade.
- Pages that refused (403) and were left alone: OnlineMetals, MatWeb, MATEC Web of Conferences, core.ac.uk. CoorsTek's own site failed on its certificate, so the 2008 chart is from a University of Chicago copy.

## PVC, UHMW, polyurethane, natural rubber, foams and more woods

- "nf" = not found on any page opened. Nothing is filled in from memory or a search summary.
- "calc" = converted or worked out here from the printed number, which is also given.
- PDF text or page images were read directly, except sources marked [W]. For those I saw only the fetch tool's extraction of the web page, not the raw page. Check [W] values before relying on them alone.
- Page numbers are PDF pages; printed page numbers are in brackets where they differ.

#### Sources

| Key | Title | URL |
|---|---|---|
| P1 | SIMONA PVC-CAW data sheet (French, rev. 29.11.2019) | https://www.sunclear.fr/img/medias/bt/PVC_RIGIDE_JONCS_GRIS7011_SIMONA_FICHE_TECHNIQUE_200421.pdf |
| P2 | Roechling Trovidur EC-N - ASTM, data sheet (EN) 753740 | https://www.roechling.com/fileadmin/assets/40/37/Trovidur%C2%AE%20EC-N%20-%20ASTM%20%E2%80%93%20Technical%20Data%20Sheet%20(EN)%20[753740].pdf |
| P2b | Roechling Trovidur EC N grey, data sheet (IT) 590994 | https://www.roechling.com/fileadmin/assets/94/09/Trovidur%C2%AE%20EC%20N%20grey%20%E2%80%93%20Technical%20Data%20Sheet%20(IT)%20[590994].pdf |
| P3 | Vycom "Typical Physical Properties: Vintec I" | https://www.polymershapes.com/wp-content/uploads/2020/04/Polymershapes_Vycom_Data-Sheet-Vintec-I.pdf |
| P4 [W] | Gehr PVC-U data sheet (SlideShare copy, 10/04) | https://www.slideshare.net/slideshow/pvc-u-properties-data-sheet-gehr/14245823 |
| P4b | Smiths Metal Centres PVC-u data sheet | https://www.smithmetal.com/pdf/plastics/pvc-u.pdf |
| P5 | Spears, Physical Properties of PVC & CPVC Pipe | https://www.spearsmfg.com/IP-4/03%20Physical%20Properties%20of%20PVC%20&%20CPVC%20Pipe.pdf |
| P6 | Wavin PVC pressure pipe systems technical guide | https://mediahub.wavin.com/m/5f1cb8b739f30d7b/original/U-PVC-O-PVC-TECHNICAL-CATALOGUE.pdf |
| P7 | Uponor PVC sewer pipes data sheet | https://brandportal.uponor.com/asset/04c01537-9e9e-4986-82f8-b8108b61c88e/Uponor_PVC_sewer_pipes_datasheet_EN.pdf |
| P8 | Direct Plastics "PVC Grey" data sheet | https://xometry.asia/wp-content/uploads/2020/11/PVC-Data-Sheet.pdf |
| U1 | Celanese GUR 4120 data sheet (PE-UHMW resin, moulded specimens) | https://plasticker.de/docs/recybase/44846_1759500889.pdf |
| U2 | Mitsubishi TIVAR 1000 colors UHMW-PE product data sheet (12/2024) | https://mcam.com/mam/51243/Bronymec-PE-TIVAR%C2%AE%201000%20UHMW-PE%20colors_en_US.pdf |
| U3 | Mitsubishi TIVAR 1000 UHMW-PE, natural & colors (ASTM sheet) | https://www.polymershapes.com/wp-content/uploads/2020/09/Material_Data_TIVAR_1000_UHMW-PE.pdf |
| U4 | Roechling Polystone M natural pressed 591002 | https://www.roechling.com/fileadmin/assets/02/10/Polystone%C2%AE%20M%20natural%20pressed%20%E2%80%93%20Technical%20Data%20Sheet%20(FR)%20[591002].pdf |
| U5 | Roechling Polystone M Natural - ASTM (EN) 717946 | https://www.roechling.com/fileadmin/assets/Polystone%C2%AE%20M%20Natural%20-%20ASTM%20%E2%80%93%20Technical%20Data%20Sheet%20(EN).pdf |
| U6 [W] | UHMWPE review, Polymers 2020 (PMC7077409) | https://pmc.ncbi.nlm.nih.gov/articles/PMC7077409 |
| U7 [W] | UHMWPE article (PMC3601552) | https://pmc.ncbi.nlm.nih.gov/articles/PMC3601552 |
| C1 | Gallagher Corp. polyurethane technical data & design guide (6-6-17) | https://gallaghercorp.com/wp-content/uploads/2017/06/Gallagher-knowledge-center-6-6-17.pdf |
| C2 | Boedeker Plastics Polyurethane Technical Guide (Die-Thane) | https://www.boedeker.com/Portals/0/Documents/Boedeker%20Plastics%20Polyurethane%20-%20Technical%20Guide.pdf |
| N1 | Angst+Pfister NR 60.01-02 data sheet (25.11.2025) | https://apsoparts.com/media/downloads/asset//std.lang.all/1-/02/NR_60_01-02.pdf |
| N2 | Test Methods for Elastomeric Bearings on Bridges, Univ. of Texas CTR 1304-2 (1995) | https://library.ctr.utexas.edu/digitized/TexasArchive/phase1/1304-2-ctr.pdf |
| N3 | Matsuzaka et al., Nippon Gomu Kyokaishi 81(1), 2008 | https://www.jstage.jst.go.jp/article/gomu1944/81/1/81_1_3/_pdf/-char/en |
| N4 | TSE Industries, Natural Rubber Material Properties | https://www.tse-industries.com/wp-content/uploads/Rubber-Material-Properties-Natural-Rubber.pdf |
| N5 [W] | AZoM, Rubbers and Elastomers - An Introduction | https://www.azom.com/article.aspx?ArticleID=317 |
| N6 [W] | Fatigue of carbon-black-filled NR, Shore A 60 (PMC6571577) | https://pmc.ncbi.nlm.nih.gov/articles/PMC6571577 |
| N7 [W] | Lubura et al., Polymers 2023 (PMC10097246) | https://pmc.ncbi.nlm.nih.gov/articles/PMC10097246/ |
| F1 | Zotefoams PIS A013 Plastazote LD45 (June 2026) | https://www.zotefoams.com/wp-content/uploads/2025/03/PIS-A013-Plastazote-LD45.pdf |
| F2 | Zotefoams PIS A012 Plastazote LD33 | https://zotefoams.com/wp-content/uploads/2025/03/PIS-A012-Plastazote-LD33.pdf |
| F3 | Zotefoams PIS A016 Plastazote LD60 | https://www.zotefoams.com/wp-content/uploads/2025/03/PIS-A016-Plastazote-LD60.pdf |
| F4 | Zotefoams PIS A037 Evazote EV50 | https://www.zotefoams.com/wp-content/uploads/2025/03/PIS-A037-Evazote-EV50.pdf |
| F5 | Zotefoams PIS A034 Evazote EV30 | https://www.zotefoams.com/wp-content/uploads/2025/03/PIS-A034-Evazote-EV30.pdf |
| F6 | Zotefoams TIS 07 Flexural Properties of Plastazote foams | https://www.zotefoams.com/wp-content/uploads/2025/03/TIS-07-Flexural-Properties-of-Plastazote-Foam.pdf |
| F7 | Gumex XPE 33 data sheet (01 Oct 2018) | https://www.gumex.cz/Files/ProductDocuments/13-Katalogov%C3%A9%20listy/12231xxx-TDS-xpe33-red-EN.pdf |
| F8 [W] | Applied Sciences 11(3) 1207, 2021 (Plastazote LD-60) | https://www.mdpi.com/2076-3417/11/3/1207 |
| F9 | Brandel & Lakes, Negative Poisson's ratio polyethylene foams | https://lakeslab.ep.wisc.edu/PoissonPolyeth.pdf |
| X1 | Johns Manville / DuPont Styrofoam XPS pipe insulation billet | https://jm.com/content/dam/jm/global/en/industrial-insulation/billet/xps-pib/JM_IND_XPS_PIB_DS.pdf |
| X2 | DuPont Styrofoam Scoreboard XPS (43-D100088) | https://stocorp.com/wp-content/content/Products_TechService/Insulation/Product%20Bulletins/styrofoam-brand-scoreboard-pis-43-D100088-enUS.pdf |
| X3 [W] | DuPont Styrofoam Highload 40 XPS | https://www.dupont.com/products/styrofoam-brand-highload-40.html |
| W5 | USDA Wood Handbook ch. 5, FPL-GTR-282 | https://research.fs.usda.gov/download/treesearch/62244.pdf |
| W4 | USDA Wood Handbook ch. 4, FPL-GTR-190 | https://research.fs.usda.gov/download/treesearch/37428.pdf |

#### 1. Rigid PVC sheet (PVC-U)

| Property | Value | Conditions | Source |
|---|---|---|---|
| Density | 1.44 g/cm3 (1.42 Vycom) | ISO 1183; ASTM D792 | P1 p1, P2 p1; P3 p1 |
| Tensile modulus | 3300 MPa SIMONA; 3000 MPa Roechling; 411,000 psi = 2834 MPa (calc) Vycom | ISO 527; ISO 527; ASTM D638 | P1 p1; P2 p1; P3 p1 |
| Poisson's ratio | 0.41 | 73 F, PVC pipe, no method given | P5 p1 |
| Yield strength | 58 MPa SIMONA; 55 MPa Roechling; 7,500 psi = 51.7 MPa (calc) Vycom | ISO 527; ISO 527; Vycom sheet prints D790 beside it | P1 p1; P2 p1; P3 p1 |
| Elongation at yield | 4 % SIMONA; 3 % Gehr and Direct Plastics | ISO 527 | P1 p1; P4; P8 p1 |
| Break strength | 30 MPa | ISO 527 | P4, P4b p2 |
| Elongation at break | 20 % Roechling; 33 % Gehr | ISO 527 | P2 p1; P4 |
| Compressive / bending strength | 75 / 80 MPa | ISO 604 / ISO 178 | P2 p1 |
| HDT 0.45 MPa | 72 C Gehr; 82 C Vycom | ISO 75 HDT/B; ASTM D648 66 psi | P4, P4b p2; P3 p1 |
| HDT 1.8 MPa | 80 C Vycom; 170 F = 76.7 C (calc) Spears, annealed | ASTM D648 264 psi | P3 p1; P5 p1 |
| HDT, load not stated | 70 C (P2), 68 C (P2b) | ISO 75 | P2 p2; P2b p2 |
| Vicat | 74 C SIMONA; 75 C Roechling; 83 C Vycom | ISO 306 B; ISO 306 B; ASTM D1525 | P1 p1; P2 p2; P3 p1 |
| Glass transition | ~70 C | sheet cites DIN 53736 | P8 p1 |
| Highest continuous temperature | 60 C | service range 0 to +60 (P1), -20 to +60 (P2) | P1 p1; P2 p2 |
| Conductivity | 0.16 W/mK (0.147 Spears; 0.15 Wavin; 0.14 Gehr) | ISO 8302; ASTM C177; DIN 52612 23 C; 20 C | P2 p2; P5; P6 p7; P4 |
| Specific heat | 1.0 J/gK | calorimetric, 23 C, PVC-U pipe | P6 p7 |
| Expansion | 80e-6 /K SIMONA; 75e-6 Roechling; 58e-6 Vycom | ISO 11359-2; same; ASTM D696 | P1 p1; P2 p2; P3 p1 |
| Friction | 0.6 | DIN 53375; surface NOT stated, so not confirmed as steel | P4, P4b p2 |
| Fatigue | nf | | |
| Creep modulus 1000 h | nf. Nearest: long-term modulus E50 = 1000 MPa against 3000 MPa short-term | sheet cites ISO 527-2 for both; stress and time not stated | P7 p3 |

Disagree by over 10%: modulus (2834 to 3300), yield (51.7 to 58), elongation at break (20 / 33), HDT 0.45 MPa (72 / 82), Vicat (74 / 83), conductivity (0.14 to 0.16), expansion (58 to 80e-6), specific heat (1.0 in P6, 1.7-2 in P8 with no method).
Do not use: P8 prints "time yield limit for 1% elongation after 1000 hrs 0.6 MPa". That would mean a creep modulus of 60 MPa, far below P7's 1000 MPa, and looks like a misplaced number.

#### 2. UHMW-PE sheet (PE 1000)

| Property | Value | Conditions | Source |
|---|---|---|---|
| Density | 0.93 g/cm3 | ISO 1183 | U1 p1, U2 p1 |
| Tensile modulus | 750 MPa TIVAR; 720 MPa GUR; >650 MPa Polystone; 552 MPa TIVAR (ASTM); 100,000 psi = 689 MPa (calc) Polystone (ASTM) | ISO 527 1 mm/min for the first two; ISO 527; ASTM D638 | U2; U1; U4; U3; U5 (all p1) |
| Poisson's ratio | 0.46 | review Table 1, average | U6 Table 1 |
| Yield strength | 17 MPa GUR; 19 MPa TIVAR ("tensile strength"); 3,100 psi = 21.4 MPa (calc) Polystone | ISO 527 50 mm/min; ISO 527; ASTM D638 73 F | U1; U2; U5 |
| Elongation at yield | 20 % GUR; 15 % TIVAR | ISO 527 | U1; U2 |
| Break strength | 40.0 MPa | "tensile strength", ASTM D638; read as break, sheet does not say | U3 p1 |
| Elongation at break | >50 %; 300 %; >350 % | ISO 527; ASTM D638; ASTM D638 | U1, U2, U4; U3; U5 |
| Compressive stress 1 / 2 / 5 % strain | 6.5 / 10.5 / 17 MPa | ISO 604, 1 mm/min | U2 p1 |
| HDT 0.45 MPa | 65 C | ISO 75 | U1 p1 |
| HDT 1.8 MPa | 42 C; 46.7 C | ISO 75; ASTM D648 | U1, U2; U3 |
| Vicat | 80 C | ISO 306 B50 | U1 p1, U4 p1 |
| Glass transition | -150 C | stated in text | U7 |
| Melting | 135 C; 130-135 C | ISO 11357 | U2; U4 |
| Highest continuous temperature | 80 C | in air, 20,000 h | U2 p1 (also U4) |
| Conductivity | 0.41; 0.40 W/mK | 23 C | U1; U2, U4 |
| Specific heat | 1.84; 1.90 J/gK | 23 C; DIN 52612 | U1; U4 |
| Expansion | 200e-6 /K | 23-100 C; also 2e-4 ISO 11359-2 | U2; U1 |
| Friction against steel (dynamic) | 0.15-0.30 | ISO 7148-2 pin on disk, 3 MPa, 0.33 m/s, steel Ra 0.7-0.9 um, 23 C | U2 p1 and note 18 |
| Friction against steel (dynamic) | 0.12 | QTM 55007 thrust washer, dry, 20 ft/min, 250 psi | U2 note 20, U3 p1 |
| Friction, static | 0.15-0.20 | method and surface not stated | U5 p1 |
| Fatigue strength (S-N) | nf. Only crack start: 1.37 +/- 0.06 MPa m^0.5, unirradiated medical grade | stress intensity range, Table 2 | U7 |
| Creep modulus | 230 MPa at 1000 h; 460 MPa at 1 h | ISO 899-1; stress not stated on the sheet | U1 p1 |

Disagree by over 10%: modulus (552 to 750), yield (17 to 21.4), yield elongation (15 / 20), HDT 1.8 MPa (42 / 46.7), friction (0.12 / 0.15-0.30).

#### 3. Cast polyurethane, 90A

GC 1090 is Gallagher's 90A compound; DT-25 is Boedeker's 90A Die-Thane.

| Property | Value | Conditions | Source |
|---|---|---|---|
| Density | 1.11 g/cm3 | ASTM D792, GC 1090 | C1 p33 (31) |
| Young's modulus | 5,100 psi = 35.2 MPa GC 1090; 7,000 psi = 48.3 MPa (calc) DT-25 | GC: method not given. DT-25: slope at origin, 22 C, "approximate" | C1 p33 (31); C2 p6 |
| Stress at 50 % | 500 psi = 3.5 MPa (both) | ASTM D412 | C1 p33; C2 p2 |
| Stress at 100 % | 1,100 psi = 7.6 MPa (both) | ASTM D412 | C1 p33; C2 p2 |
| Stress at 300 % | 2,100 psi = 14.5 MPa (both) | ASTM D412 | C1 p33; C2 p2 |
| Break strength | 4,500 psi = 31.1 MPa as printed (both 4,500 psi) | ASTM D412 | C1 p33; C2 p2 |
| Elongation at break | 450 % (both) | ASTM D412 | C1 p33; C2 p2 |
| Yield | nf, none given | | |
| Compression | 1,200 psi = 8.3 MPa (calc) at 10 % deflection | shape factor 1.0, DT-25. It is a stress, though the sheet calls it "compression modulus" | C2 p2 |
| Highest design strain in compression | 10 % long-term static; 15 % at 0.32 Hz; 25 % at 0.16 Hz | 90A | C1 p15 (13) |
| Highest recommended deflection | 25 % | DT-25 | C2 p2 |
| Poisson's ratio | nf | C2 says only that urethane is in effect incompressible | |
| HDT / Vicat | nf | | |
| Glass transition | nf. Brittleness temperature below -70 C | ASTM D2137 | C1 p33 |
| Highest temperature | 70 C recommended for most dynamic uses; 93 C is the dynamic limit | general urethane, strength about half at 93 C | C1 p4 (2) |
| Conductivity | 0.92 BTU in/(h ft2 F) = 0.133 W/mK (calc) | GC 1090; unit taken from note 2 of the table | C1 p24 |
| Specific heat | nf | | |
| Expansion | 0.95e-4 /F = 171e-6 /K (calc) | 0 to 100 C, GC 1090 | C1 p24, p33 |
| Friction against steel (kinetic) | about 0.6 | READ OFF A GRAPH at 90A: 125 RMS steel, dry, 20 lb, 52 ft/min, 75 F | C1 p22 (20) |
| Fatigue | nf as a number | | |
| Creep modulus 1000 h | nf | | |

Disagree by over 10%: Young's modulus (35.2 / 48.3). Everything else in tension agrees.

#### 4. Natural rubber, 60A

| Property | Value | Conditions | Source |
|---|---|---|---|
| Density | 1.12 +/- 0.05 g/cm3 | black compound, 60 +/-5 Shore A | N1 p1 |
| Young's modulus | 537 psi = 3.70; 645 = 4.45; 645 = 4.45; 500-600 = 3.4-4.1 MPa (calc) | hardness 60, four references | N2 Table 3.2, p50 (37) |
| Shear modulus | 114 to 200 psi = 0.79 to 1.38 MPa (calc); 154 psi = 1.06 MPa in the two references that give E = 645 | hardness 60, nine references (some cover neoprene) | N2 Table 3.2, p50 (37) |
| Poisson's ratio | 0.49989 | rubber, very low strain | N2 p46 (33) |
| Bulk modulus | 1000-1300, unit garbled on the page, read as MPa | general rubber | N5 |
| Tensile strength | 20 MPa; minimum 17.24 MPa | ISO 37; AASHTO 1973, 60 duro, D412 | N1 p1; N2 Table 2-2, p30 |
| Elongation at break | 500 %; minimum 400 % | ISO 37; AASHTO 1973 | N1 p1; N2 Table 2-2, p30 |
| Yield | nf, none given | | |
| HDT / Vicat | nf | | |
| Compression set | 30 % | ISO 815-1, 22 h 70 C | N1 p1 |
| Glass transition | nf as a number. Only "below -41 C" by DMA, Shore A 60 | | N6 |
| Temperature range | -50 to 85 C; 200 F = 93 C max (calc) | approximate; general NR | N1 p1; N4 p1 |
| Conductivity | about 0.26 W/mK with 35 phr black; about 0.16 unfilled | READ OFF A GRAPH, laser flash, 2 mm, unaged | N3 Fig. 4, p3 (5) |
| Specific heat | about 1.54 J/gK with 35 phr black; about 1.76 unfilled | READ OFF A GRAPH, DSC | N3 Fig. 3c, p3 (5) |
| Cross-check, NR/SBR with 40 phr black | 0.28 W/mK; 1.82 J/gK; 1020 kg/m3 | model inputs, blend not pure NR | N7 Table 1 |
| Expansion | nf | | |
| Friction against steel | nf | | |
| Fatigue | nf as strain against life | N6 tests Shore A 60 but tabulates no lives | |
| Creep modulus 1000 h | nf | | |

Disagree by over 10%: Young's modulus (3.4 to 4.45), shear modulus (0.79 to 1.38), specific heat of black-filled rubber (1.54 / 1.82, different polymers). N4's density of 0.93 looks like raw rubber, not a 60A compound.

#### 5. Cross-linked polyethylene foam

| Property | LD33 (F2 p1) | LD45 (F1 p1) | LD60 (F3 p1) | XPE 33 (F7 p1) |
|---|---|---|---|---|
| Density, kg/m3 | 33 | 45 | 60 | 33 +/-5 |
| Compression stress 10 %, kPa | nf | nf | nf | >32 |
| Compression stress 25 %, kPa | 66 | 91 | 124 | >48 |
| Compression stress 40 %, kPa | nf | nf | nf | nf |
| Compression stress 50 %, kPa | 134 | 164 | 204 | >98 |
| Tensile strength, kPa | 416 | 537 | 618 | >176 |
| Elongation at break, % | 148 | 155 | 141 | >120 |
| Compression set 25 %, 22 h, 23 C, after 24 h | 4 % | 3 % | 3 % | <=7 % |
| Highest temperature, C | 95 | 100 | 100 | 90 |
| Conductivity at 10 C, W/mK | 0.039 | 0.041 | nf | 0.036 (0.039 at 40 C) |
| Flexural modulus, MPa (F6 p1) | 0.7 | 1.0 | 1.7 | nf |

Conditions: Zotefoams compression and tension ISO 7214:2012, conductivity ISO 8301; XPE 33 ISO 3386/1, ISO 1798, DIN 52612, with minimum values. Zotefoams' highest temperature is where a 100x100x25 mm piece shrinks 5 % in 24 h, not a load rating. Flexural modulus is a one-off test (BS 4370-4 method 14, modified, skins removed).

| Property | Value | Conditions | Source |
|---|---|---|---|
| Poisson's ratio, LD-60 | 0.32 +/- 0.03, falling to 0.18 at 200 /s | compression, 0.005 /s | F8 |
| Young's modulus, LD-60 | about 1 MPa | quasi-static | F8 |
| Poisson's ratio, closed-cell PE foam 37 kg/m3 | 0.37 | 15 % compression, as received | F9 Fig. 6, p11 |
| Young's modulus, same foam | 1.0 / 1.0 / 0.97 MPa | three directions | F9 p5 |
| Specific heat, expansion, friction, fatigue, creep modulus, glass transition | nf | | |

Disagree by over 10%: 33 kg/m3 foam, LD33 typical values against XPE 33 minimum values (66 / >48, 134 / >98, 416 / >176); LD-60 modulus, about 1 MPa in compression (F8) against 1.7 MPa in bending (F6).

#### 6. EVA foam

| Property | EV30 (F5 p1) | EV50 (F4 p1) |
|---|---|---|
| Density, kg/m3 | 30 | 50 |
| Compression stress 25 %, kPa | 39 | 50 |
| Compression stress 50 %, kPa | 100 | 116 |
| Compression stress 10 % and 40 % | nf | nf |
| Tensile strength, kPa | 520 | 749 |
| Elongation at break, % | 205 | 243 |
| Compression set 50 %, 22 h, 23 C, after 24 h | 4 % | 2 % |
| Highest temperature, C | 65 | 65 |
| Conductivity | nf | nf |
| Poisson's ratio, modulus, specific heat, expansion, friction, fatigue, creep modulus | nf | nf |

Conditions: ISO 7214:2012; highest temperature defined by shrinkage as above.

#### 7. XPS foam board

| Property | Value | Conditions | Source |
|---|---|---|---|
| Density | 32.5 kg/m3 | ASTM D1622, billet, C578 Type XIII | X1 p2 |
| Compressive strength | 138 kPa billet; min 25 psi = 172 kPa (calc) Scoreboard; min 40 psi = 276 kPa (calc) Highload 40 | ASTM D1621 | X1 p2; X2 p2; X3 |
| Compressive modulus | 1,400 psi = 9.65 MPa | typical, Highload 40 | X3 |
| Flexural strength | 60 psi = 414 kPa (calc) billet, with skin; min 50 psi = 345 kPa (calc) Scoreboard | X2: ASTM C203 | X1 p2; X2 p2 |
| Highest temperature | 73.9 C (165 F) | | X1 p2; X2 p2 |
| Conductivity | 0.037 W/mK billet; R 5.0 per inch = 0.029 W/mK (calc) boards | ASTM C518, 24 C mean; billet aged 180 days | X1 p2; X2 p2, X3 |
| Expansion | 3.5e-5 /F = 63e-6 /K (calc) | ASTM D696 | X2 p2; X3 |
| Tensile strength, Poisson's ratio, specific heat, friction, fatigue, creep modulus | nf | | |

Disagree by over 10%: conductivity (0.037 / 0.029), different products. The three products are different strength grades, so do not mix strength from one with modulus from another. Rigid polyurethane board: not looked for.

#### 8. Woods at 12 % moisture

W5 Table 5-3a, p4-8 (5-4 to 5-8), clear specimens. Table prints kPa; MPa here.

| Property | Sugar maple | Black walnut | American beech | Black cherry | Douglas-fir, Coast |
|---|---|---|---|---|---|
| Specific gravity (oven-dry mass, volume at 12 %) | 0.63 | 0.55 | 0.64 | 0.50 | 0.48 |
| Density at 12 %, kg/m3 (calc: SG x 1.12 x 1000) | 706 | 616 | 717 | 560 | 538 |
| Modulus of rupture, MPa | 109 | 101 | 103 | 85 | 85 |
| Modulus of elasticity, bending, MPa | 12,600 | 11,600 | 11,900 | 10,300 | 13,400 |
| Compression parallel, MPa | 54.0 | 52.3 | 50.3 | 49.0 | 49.9 |
| Compression perpendicular, MPa | 10.1 | 7.0 | 7.0 | 4.8 | 5.5 |
| Shear parallel, MPa | 16.1 | 9.4 | 13.9 | 11.7 | 7.8 |
| Tension perpendicular, MPa | nf (dash in table) | 4.8 | 7.0 | 3.9 | 2.3 |
| Side hardness, N | 6,400 | 4,500 | 5,800 | 4,200 | 3,200 |
| Tension parallel, tested GREEN, MPa (Table 5-7, p26) | 108.2 | nf | 86.2 | nf | 107.6 (Interior North) |
| Conductivity across grain, 12 %, W/mK (W4 Table 4-7, p13-14) | 0.18 | nf (not in table) | 0.18 | 0.15 | 0.14 |

Other Douglas-fir at 12 % (SG / MOR / MOE / comp. par. / comp. perp. / shear / tension perp., MPa): Interior West 0.50 / 87 / 12,600 / 51.2 / 5.2 / 8.9 / 2.4; Interior North 0.48 / 90 / 12,300 / 47.6 / 5.3 / 9.7 / 2.7; Interior South 0.46 / 82 / 10,300 / 43.0 / 5.1 / 10.4 / 2.3.

Elastic ratios (W5 Table 5-1, p2) and Poisson's ratios (Table 5-2, p3), about 12 %. American beech is in neither table: nf.

| | Sugar maple | Black walnut | Black cherry | Douglas-fir |
|---|---|---|---|---|
| ET/EL | 0.065 | 0.056 | 0.086 | 0.050 |
| ER/EL | 0.132 | 0.106 | 0.197 | 0.068 |
| GLR/EL | 0.111 | 0.085 | 0.147 | 0.064 |
| GLT/EL | 0.063 | 0.062 | 0.097 | 0.078 |
| GRT/EL | nf | 0.021 | nf | 0.007 |
| mu LR | 0.424 | 0.495 | 0.392 | 0.292 |
| mu LT | 0.476 | 0.632 | 0.428 | 0.449 |
| mu RT | 0.774 | 0.718 | 0.695 | 0.390 |
| mu TR | 0.349 | 0.367 | 0.282 | 0.374 |
| mu RL | 0.065 | 0.052 | 0.086 | 0.036 |
| mu TL | 0.037 | 0.036 | 0.048 | 0.029 |

For all the woods:

| Property | Value | Conditions | Source |
|---|---|---|---|
| EL from bending modulus | increase the table value by 10 % | removes shear deflection; do this before using the ratios | W5 Table 5-1 note a, Table 5-3a note c |
| Tension parallel at 12 % | about 32 % higher than green for hardwoods, 13 % for softwoods | average | W5 Table 5-7 note a |
| Spread between pieces (coefficient of variation) | MOR 16 %, MOE 22 %, comp. par. 18 %, comp. perp. 28 %, shear 14 %, tension perp. 25 %, SG 10 % | clear wood | W5 Table 5-6, p26 |
| Conductivity formula | k = G(0.1941 + 0.004064 x) + 0.01864 W/mK | across grain, G > 0.3, about 24 C, x = moisture % below 25; table may be off by 20 % | W4 eq. 4-15, p11 |
| Conductivity along grain | 1.5 to 2.8 times across, average about 1.8 | | W4 p11 |
| Black walnut conductivity by the formula | 0.15 W/mK (calc, SG 0.55, 12 %) | not a printed value | W4 eq. 4-15 |
| Specific heat | 1.6 J/gK at 17 C; 1.7 at 27 C | 12 % moisture, any species | W4 Table 4-8, p15 |
| Expansion along grain | 3.1 to 4.5e-6 /K | oven-dry | W4 p14 |
| Expansion across grain | radial (32.4 G0 + 9.9)e-6 /K; tangential (32.4 G0 + 18.4)e-6 /K | oven-dry, G0 = oven-dry SG | W4 eq. 4-19a, 4-20a, p15 |
| Kinetic friction | 0.3 to 0.5 | smooth dry wood on hard smooth surfaces; 0.5 to 0.7 at intermediate moisture | W4 ch. 4 "Friction Properties" (printed 4-17) |
| Fatigue, bending | 30 % of static strength at 30 million cycles, fully reversed; 40 % at range ratio 0; 60 % at 2 million, ratio 0.1 | clear straight grain, 12-15 % moisture | W5 Table 5-17, p41 |
| Fatigue, tension parallel | 50 % at 30 million cycles, ratio 0.1 | same | W5 Table 5-17, p41 |

#### Pages that did not open

poly.gwp.co.uk, netzsch.com, basf.com, covestro.com and repository.mmu.ac.uk answered 403; hal-univ-rennes1 showed a bot check; Springer redirected to a sign-in. None were retried another way. apps.dtic.mil, ejs.journals.ekb.eg and theses.gla.ac.uk did not answer.

## Metals, read again

Every row was read on an opened page or PDF ("opened: yes") unless it says not found. PDFs were read from their text; the key tables for A356, 380 and C51000, the magnesium bend chart and the zinc creep chart were also checked by eye. HTML pages (ASTM store, US Code of Federal Regulations, Tata, zinc.org stress page, Waterloo, NIMS, patent, J-STAGE abstract) were read through the fetch tool's quotes. "Arithmetic" marks my own sum, not a printed value.

#### Values to change first

- A356.0-T6 sand cast fatigue: 90 is the permanent-mould T61 value. Sand cast T6 is **55 MPa**.
- DX51D+Z: **no yield strength is specified**. 140 MPa is DX52D's minimum.
- Grey iron class 30 in pressure parts: **232 C (450 F)**, not 343 C. 343 C is for class 40 and up.
- Grey iron fatigue: 90 MPa in bending but only **50 MPa in tension-compression**. 97 was not found.
- Zamak 3: 100 C is a rough guide only. Long-term stress at 95 C is about 2 MPa by the zinc association's equation; about 20 MPa at 25 C.
- C36000 at 120 C, AZ31B-H24 at 150 C, the 8t bend and the 80 C aluminium clause: **no opened page states them**.

#### Table

| Item (current) | Value read, units, conditions | Page title | URL | Page/table | Opened | Verdict |
|---|---|---|---|---|---|---|
| 1. A356.0-T6 sand fatigue (90 MPa) | T6 sand **55 MPa (8 ksi)**; T61 permanent mould 90 MPa (13 ksi). 5e8 cycles, fully reversed, rotating beam. (Plain 356 T6: sand 60, permanent mould 90) | Rio Tinto, Primary aluminum foundry alloys, 4th ed., April 2019 | https://riotinto.com/can/-/media/content/documents/products/aluminium/rt-aluminium-foundry.pdf | p. 22 (356: p. 21) | yes | **Should be 55** for sand cast |
| 2a. A380 elongation (3.5 %) | 3.5 % in 50 mm, as die cast (also fatigue 138 MPa at 5e8) | Rio Tinto, as above | as above | p. 31 | yes | Confirmed |
| 2b. A380 conductivity (96) | 96.2 W/m K, for 380.0, quoting NADCA 2006 Sec. 3 | Chicago White Metal, CWM Die Casting Design and Specification Guide | https://www.globalspec.com/ChicagoWhiteMetalCasting/REF/CWMDieCastingDesignandSpecificationGuide.pdf | p. 5, Table 1 | yes | Confirmed |
| 2c. A380 density (2.71) | A380: 2.71 g/cm3 (die caster's page, no source given). 380.0: 2.74 g/cm3 (CWM table, NADCA 2006) | A380 Aluminum Alloy 101: Composition and Properties; CWM guide | https://aludiecasting.com/a380-aluminum-alloy-properties/?amp=1 ; CWM as above | physical table; p. 5 Table 1 | yes | Confirmed, weak source; 1 % apart |
| 2d. A380 expansion (21.8e-6) | A380: 21.8e-6/K (die caster's page). 380.0: 22.0e-6/K (CWM table) | as 2c | as 2c | as 2c | yes | Confirmed, weak source; 1 % apart |
| 2e. A380 Poisson (0.33) | Not on any opened page. NADCA's own table was not opened | - | - | - | - | **Not found** |
| 3. DX51D+Z yield (140 MPa least) | Re: no value ("-"). Rm 270-500 MPa, elongation 22 % min | Metallic coated steel for forming, Tata Steel (EN 10346:2015) | https://products.tatasteelnederland.com/products/engineering/metallic-coated/steel-for-forming | DX51D properties table | yes | **No minimum exists**; do not call 140 a guaranteed value |
| 3. same, second maker | DX51D: Re "-", Rm 270-500, A80 22 %. DX52D: Re **140-300** | thyssenkrupp, Product information scalur+Z, April 2019 | https://www.thyssenkrupp-steel.com/media/content_1/publikationen/produktinformationen/scalur_z_1/thyssenkrupp_scalurz_product_information_steel_en.pdf | p. 5 | yes | Agrees; 140 is DX52D's |
| 4. 316 fatigue (207 MPa at 1e7) | 316L as received (Rm 526, Rp0.2 245 MPa): **183.9 MPa** at 1e7, R=-1, axial, polished, room temperature. 122.6 MPa at 300 C | High-Cycle Fatigue Behavior of Type 316L Stainless Steel, Materials Transactions 47 (2006) 409 | https://www.jstage.jst.go.jp/article/matertrans/47/2/47_2_409/_pdf/-char/en | p. 411, Table 3 | yes | 207 not found; 184 is the best tested value |
| 4. same | "about 35 percent of the tensile strength" at 10 million cycles in air, for austenitic grades as a group; no single value is representative. Minimum Rm 515 MPa, so 180 MPa (arithmetic) | Allegheny Ludlum Types 316/316L/317/317L blue sheet | https://ncsx.pppl.gov/NCSX_Engineering/Materials/StainlessSteel/316_317data.pdf | p. 11; Rm p. 6 | yes | Agrees with 184 |
| 4. same | 316: 270 MPa, reverse bending (INCO data, NiDI 2978). Cycles not stated | Fatigue of Metals: Part Three, Total Materia | https://www.totalmateria.com/articles/fatigue-of-metals-3/ | Table 1 | yes | **Disagrees**: 47 % above 184 (bending, not axial) |
| 5. 430 fatigue (179 MPa at 1e7) | **35 to 45 % of tensile** at 1e7, annealed sheet; tensile 66-79 ksi. That is 159-245 MPa (arithmetic) | ATI 430 Technical Data Sheet, version 1 (7/13/2012) | https://www.atimaterials.com/Products/Documents/datasheets/stainless-specialty-steel/ferritic/ati_430_tds_en.pdf | p. 3 | yes | 179 not printed but inside the range; keep, cite the ratio |
| 5. same | SUS430 annealed bar, Rm 493.9 MPa: 301.6 MPa rotating bending, 299.7 axial reversed. Mean limits; cycles not stated; scanned text partly garbled | NRIM Special Report 93-02, Basic Fatigue Properties of JIS Steels for Machine Structural Use | https://mdr.nims.go.jp/filesets/d791e182-a91a-4308-8a33-237c10063c16.md | Table A3 | yes | **Disagrees**: higher; 179 is the cautious side |
| 6. C36000 highest temperature under load (120 C) | ASTM B16 (the C36000 rod standard), soft and half hard: air and hydraulic service only, "maximum design temperature of 150 F" (**66 C**). A marine piping rule, not a creep limit | 46 CFR 56.60-2 | https://www.law.cornell.edu/cfr/text/46/56.60-2 | Table 1, note 2 | yes | **120 not found**. 66 C is the only limit read |
| 6. same | Stress relief 200-300 C for 1-3 h; no service limit given | Wieland-Z23, CuZn36Pb3 (German) | https://www.wieland.com/de/content/download/9839/file/Z23_EX_EN.pdf | p. 1 | yes | No service limit |
| 7. C51000 fatigue (1/3 of tensile at 1e7) | "about 1/3 of the tensile strength", 1e7 cycles, reversed bending. H02 tensile 400-505 MPa | Wieland-B15, CuSn5, C51000 | https://www.wieland.com/da/content/download/9884/file/B15_RP_EN.pdf | p. 2; tempers p. 1 | yes | **Confirmed**: 150 MPa for 455 |
| 7. same, test data | Hard temper, Rm 607 MPa, reversed bending: 194 MPa at 0.8e7-1.2e7 cycles (0.32 of tensile); no failure at 174-182 MPa after 1e8. The file counts reversals (2N); halved here | france PhosphorBronze510 hard, Univ. of Waterloo | https://fde.uwaterloo.ca/Fde/Materials/Other/France/france-PhosphorBronze510-hard.html | data list | yes | Supports 1/3 |
| 7. same, 1e8 cycles | H04 strip 172 MPa (Rm 579); H08 strip 152 MPa (Rm 710). **H02 is blank** | C51000 (Phosphor Bronze, 5% A), National Bronze | https://www.nationalbronze.com/pdfs/C51000.pdf | p. 1 | yes | About 0.3 for hard strip, 0.21 for spring |
| 8a. Grey iron fatigue (97 MPa at 1e7) | EN-GJL-200 (listed as A48 class 30): bending **90 MPa**, tension-compression **50 MPa**. Cycles not stated | Kemptener Eisengiesserei, Werkstofftabelle GJL ver. 2018 (works standard based on EN 1561) | https://www.ke-ag.de/wp-content/uploads/2018/10/Werkstofftabelle-GJLver2018.pdf | p. 1 | yes | **Should be 90 bending, 50 axial** |
| 8a. same, test data | Grey iron Rm 228 MPa, axial load control, no mean stress: 80 MPa lasted 4.5e5 cycles (902,106 reversals); 99 MPa lasted 0.8e4-2.4e4. Digitised from graphs; failure or run-out not marked | fashGreyFe loadCtrl, Univ. of Waterloo | https://fde.uwaterloo.ca/Fde/Materials/Iron/fashGreyFe-loadCtrl.html | data list | yes | 97 is too high for direct load at 1e7 |
| 8a. cycles | 10 million cycles is taken as infinite life for ferrous metals | Mechanical Properties of Gray Iron - Fatigue Properties, Atlas Foundry | https://atlasfdry.pages.dev/grayiron-fatigue | text | yes | 1e7 is a fair basis; no class 30 value there |
| 8b. Grey iron temperature (343 C) | "Castings of all classes are suitable for use up to 450 F (**230 C**)"; above that to 650 F only class 40 to 60 | ASTM A278/A278M-01(2015) | https://store.astm.org/a0278_a0278m-01r15.html | scope 1.2.1 | yes | **Should be 230 C** for class 30 |
| 8b. same | Cast iron parts "must not be used at temperatures above 450 F" (232 C) | 46 CFR 56.60-10 | https://www.law.cornell.edu/cfr/text/46/56.60-10 | para (a) | yes | Agrees |
| 8c. Grey iron modulus, Poisson | E **88-113 GPa** (falls with load), Poisson **0.26**. Waterloo test iron: 96 GPa | Kemptener table; Waterloo, both as above | as above | p. 1 | yes | Use about 100 GPa and 0.26 |
| 9a. AZ31B-H24 fatigue (80 MPa at 1e7) | "about 80 MPa" at 10 million cycles, estimated with a Weibull function from fully reversed strain-controlled tests, smooth rolled sheet. Load-controlled R=-1 tests ran only at 100-140 MPa | Characterization and modelling of quasi-static and fatigue notch effect in AZ31B-H24 rolled sheet, thesis, Univ. of Waterloo, 2018 | https://uwspace.uwaterloo.ca/handle/10012/14062 | abstract (PDF p. 3) and PDF p. 74-75 | yes | **Confirmed**, as an extrapolation |
| 9b. AZ31B-H24 highest temperature (150 C) | Only a forming limit: H24 sheet is hot formed "below 160 C (325 F) to avoid alloy softening"; effects of repeated heating add up | US5316598A, Superplastically formed product from rolled magnesium base metal alloy sheet | https://patents.google.com/patent/US5316598A/en | description | yes | **Service limit not found**; 150 sits just under the softening point |
| 9b. same | No temperature is given | Smiths High Performance, AZ31B Magnesium, 11.02.2025 | https://www.smithshp.com/assets/pdf/magnesium/az31b-magnesium-english.pdf | p. 1 | yes | A search summary said 150 C; this edition does not |
| 9c. AZ31B-H24 cold bend (8t) | AZ31 sheet 1.2 mm, 90 degree V-bend: **5t** at room temperature, 4t at 100 C, 3t at 200 C. Temper not stated | Formability of stamping magnesium-alloy AZ31 sheets, J. Mater. Process. Technol. 142 (2003) 643 | https://scholars.lib.ntu.edu.tw/bitstreams/50d730b6-cb97-4e0b-907a-4db566f76112/download | p. 647, Fig. 11 | yes | **8t for H24 not found**; 8 is on the safe side |
| 9c. same | AZ31 sheet 0.5 mm: cracks below 1.5 mm punch radius (3t). Temper not stated | Journal of Japan Institute of Light Metals 55 (4) 181 | https://www.jstage.jst.go.jp/article/jilm/55/4/55_4_181/_article | abstract | yes | Disagrees with 5t (thinner sheet) |
| 10a. Zamak 3 highest temperature (95 C) | **100 C** in stressed use, 150 C unstressed, for ZP3 and ZP5; called historical and a rough guide only | Eng. properties: stress and strain, zinc.org | https://diecasting.zinc.org/properties/en/design/eng_prop_a_stress-and-strain/ | text | yes | 95 is close; safe only for short loads |
| 10b. Zamak 3 sustained stress | No single number. Equation: ln S = (C' + Q/RT - ln t)/n, S in MPa, t in s, n 3.5, Q 106 kJ/mol, valid 25-120 C and up to 50 MPa. Multiply by 0.8 for ageing; put a further factor of 2 on life or strain. C' read off the chart: -13.4 (0.2 %), -11.8 (0.5 %), -11.05 (1 %) | Zinc Diecasting Alloys: Mechanical Properties, zinc.org | https://diecasting.zinc.org/properties/en/alloy_properties/eng_prop_mechanical-properties/ | Creep Properties and chart | yes | Use the equation; results below |
| 11. Aluminium, start of strength loss (80 C) | The EN 1999-1-1 and Aluminum Design Manual clauses were not opened (one forum page and the BSI preview refused) | - | - | - | - | **80 C not found** |
| 11. same, 6082-T6 | Rp0.2: 288 at 20 C, 278 at 100 C, 243 at 150 C, 190 at 200 C. Measured factor 0.97 / 0.84 / 0.66; Eurocode 9 factor quoted there **0.90 at 100 C**, 0.79 at 150 C, 0.65 at 200 C | Experimental Analysis of the Behaviour of Aluminium Alloy EN 6082AW T6 at High Temperature, Metals 2017, 7, 126 | https://eprints.whiterose.ac.uk/114499/3/metals-07-00126.pdf | p. 4, Tables 1 and 3 | yes | 80 C start is consistent with 10 % off at 100 C |
| 11. same, general | Strengths "drop rapidly above 100 C"; creep matters above about 95 C | Aluminium at elevated temperatures | https://aluminium-guide.com/aluminium-elevated-temperatures/ | text | yes | 80 is cautious. Nothing read for 2xxx or 7xxx |
| 12. C110 half hard temperature (120 C) | Softening "occurs at temperatures above **150 C**"; would run "at a temperature of **105 C** for periods of 20-25 years"; 250 C for a few seconds. Annealed, 26 MPa at 150 C: creeps 0.022 % per 1000 h | Copper for Busbars, CDA Publication 22 / ECI Cu0201, May 2014 | https://payapress.com/wp-content/uploads/2026/07/Copper-for-Busbars.pdf (copy on a third-party site) | p. 11; Table 4, p. 12 | yes | **Should be 105 C** for long life; 120 not found |
| 13a. A356 castings, start of loss (80 C) | 356.0-T6 sand, Rp0.2: 165 at 24 C, 165 at 100 C, 140 at 149 C, 55 at 204 C. Rm 230 / 220 / 160 / 85. A356.0-T61 permanent mould, Rp0.2: 205 / 195 / 115 / 55. Lowest in 10,000 h at temperature | Rio Tinto, as item 1 | as item 1 | p. 48 | yes | **Should be about 100 C** (yield loss to 100 C: 0-5 %) |
| 13b. 380 die cast, start of loss (80 C) | 380.0-F die, Rp0.2: 165 at 24 C, 165 at 100 C, 150 at 149 C, 110 at 204 C. Rm 330 / 310 / 235 / 165. Same exposure | Rio Tinto, as item 1 | as item 1 | p. 50 | yes | **Should be about 100 C** (Rm already 6 % down there) |

#### Zamak 3 sustained stress from the zinc.org equation (arithmetic)

MPa, with the 0.8 ageing factor applied. The factor of 2 on life or strain is not applied. C' was read off a chart, so allow about 5 %.

| Temperature | Life | 0.2 % creep | 0.5 % creep | 1 % creep |
|---|---|---|---|---|
| 25 C | 1 year | 25 | 40 | 50 |
| 25 C | 10 years | 13 | 21 | 26 |
| 25 C | 20 years | 11 | 17 | 21 |
| 60 C | 10 years | 4 | 6 | 7 |
| 95 C | 1000 h | 5 | 7 | 9 |
| 95 C | 10 years | 1 | 2 | 2.5 |

#### Pages that refused or failed

Refused (403) and left alone: alloys.copper.org, dynacast.com, nickelinstitute.org, prochem.com.au (Nickel Institute 9014), onlinemetals.com, eng-tips.com, thefabricator.com, webstore.ansi.org. Did not load: apps.dtic.mil. MIL-HDBK-5J on everyspec.com is over the fetch size limit, so its magnesium chapter was not read.

## Plastics, boards, laminate and rubbers, read again

Every value was read on a document that was opened, except lines marked NOT FOUND. "calc" = my own unit conversion or arithmetic. "eye" = read off a chart by eye. "WF" = the web page was read through the fetch tool's page reader, not from a saved file. Page numbers are PDF pages.

Two sources are used many times:
- **FAA** = "Polymer Flammability", Lyon & Janssens, DOT/FAA/AR-05/14, 2005, Table A-3 (room temperature; compiled values), p74-77. https://rosap.ntl.bts.gov/view/dot/16407/dot_16407_DS1.pdf
- **NIST** = "An analysis of the sensitivity of the rate of buoyancy-driven flame spread on a solid material to uncertainties in the pyrolysis and combustion properties. Is accurate prediction possible?", Ding, Leventon, Stoliarov, Table 2, p17 (cp fits, stated uncertainty 15%; T taken as kelvin, inferred from the text). https://tsapps.nist.gov/publication/get_pdf.cfm?pub_id=934453

| # | Item [table value] | Value read, units, conditions | Source title, URL, page/table | Opened | Verdict |
|---|---|---|---|---|---|
| 1 | PC/ABS Poisson [0.35] | 0.38 (grade TC-45M; paper gives no test method or reference) | "Study of Dynamic Failure Behavior of a Type of PC/ABS Composite", sec. 3.3 (WF). https://www.mdpi.com/1996-1944/17/8/1728 | yes | 0.35 not found; only opened value is 0.38, weak source |
| 1 | PC/ABS conductivity [0.2] | 0.25 W/mK, no standard given | "Data Sheet: PC - ABS" (Xometry), p1. https://xometry.asia/wp-content/uploads/2021/03/PC-ABS.pdf | yes | 0.2 not confirmed; 0.25 read. FAA gives PC 0.20 and ABS 0.26, so 0.2-0.25 is plausible |
| 1 | PC/ABS specific heat [1260] | 1500 J/kgK (no standard); 1400 J/kgK (no method) | Xometry sheet above, p1; MDPI 17/8/1728 above, sec. 3.3 | yes | should be about 1400-1500 |
| 1 | PC/ABS Tg / Vicat [105 C] | Tg about 125 C (Cycoloy 1200HF); Tg 109 C (Xometry, unnamed grade) | "Investigation of Fatigue Behavior of ABS and PC-ABS Polymers at Different Temperatures" (WF), https://www.mdpi.com/1996-1944/11/10/1818 ; Xometry sheet, p1 | yes | sources disagree by over 10%; for Bayblend T65/Cycoloy use about 125 |
| 1 | same, Vicat | Bayblend T65 XF: B50 118 C, B120 120 C (ISO 306), HDT 0.45 MPa 122 C. Cycoloy C1200HF: B50 130 C, HDT 0.45 MPa 129-130 C | "Bayblend T65 XF" ISO datasheet, p1, https://www.protolabs.com/media/y5hnhojw/bayblend_t65_xf_iso_en.pdf ; "CYCOLOY C1200HF resin", p2, https://sushengpolymer.com/media/pdf/vwwD9B_CYCOLOY-C1200HF-resin.pdf | yes | 105 is too low: should be 118-130 by grade |
| 2 | ABS specific heat [1260] | 1500 J/kgK, room temp. | FAA, p74 | yes | should be about 1400-1500 |
| 2 | same | 0.348 Btu/lb F at about 120 F = 1460 J/kgK at about 50 C (eye, calc; ASTM D3417; chart starts near 100 F) | "CYCOLAC Resin MG47 - Americas", p8. https://protolabs.com/media/lcwfkxga/cycolac-mg47.pdf | yes | supports 1400-1500 |
| 2 | same | 1580+1.30T = 1970 J/kgK at 298 K (calc) | NIST, p17 | yes | disagrees by over 10% (about 30% above FAA) |
| 2 | ABS Tg [105 C] | 104 C (DSC 2nd heating, 20 C/min, LEGO ABS, SAN phase); about 96 C (Sicoflex S460); 110.8 / 112 C (DMA E' / E'', printed) | "A Thermal Analytical Study of LEGO Bricks for Investigating Light-Stability of ABS", sec. 3.1 (WF), https://www.mdpi.com/2073-4360/15/15/3267 ; MDPI 11/10/1818 above; "Wear and Dynamic Mechanical Analysis (DMA) of Samples Produced via Fused Deposition Modelling (FDM) 3D Printing Method", sec. 3.2 (WF), https://www.mdpi.com/2073-4360/16/21/3018 | yes | confirmed |
| 3 | HIPS Poisson [0.41] | NOT FOUND | - | no | not found |
| 3 | HIPS Tg [100 C] | 91.6 C (DSC 2nd heating, 10 K/min; recycled test cassettes, mainly HIPS; range 89-92) | "Upcycling of SARS-CoV-2 Rapid Antigen Test Cassettes into Flame Retardant Plastics", sec. 3.2, Table 3 (WF). https://www.mdpi.com/1996-1944/17/10/2384 | yes | should be about 92 (DSC) |
| 3 | same | 89.4 C (DMA loss modulus), 114 C (DMA tan delta peak), printed HIPS | MDPI 16/21/3018 above, sec. 3.2 | yes | tan delta runs high; 100 lies between the methods |
| 3 | HIPS specific heat [1400] | 1400 J/kgK; 590+3.40T = 1600 at 298 K (calc) | FAA, p75; NIST, p17 | yes | confirmed by FAA; NIST 14% higher |
| 3 | HIPS HDT 0.45 MPa [84 C] | 93.0 C at 0.45 MPa unannealed; 83.0 C at 1.8 MPa (ASTM D648) | "STYRON 498". https://protolabs.com/media/05ohjv1g/styron-498.pdf | yes | should be 93 for this grade; 84 looks like the 1.8 MPa figure |
| 4 | Cast acrylic flexural fatigue, fully reversed [18 MPa at 1e6] | NOT FOUND at a stated 1e6 or 1e7. Nearest: 38.0 MPa "Alternating Bending Strength (Unnotched Specimen); ISO 4137", cycles NOT stated | "Plexiglas GS CC Soundstop Extruded Acrylic - myChem" (distributor; its text calls it cast) (WF). https://mychem.ir/en/product/plexiglas-gs-cc-soundstop-extruded-acrylic/ | yes | 18 not found; the one alternating-bending figure is twice as high but has no cycle count |
| 4 | same, tension | Threshold 21 MPa for base material, tension, R = 0, 1 Hz, 20 C, limit set at 1e5 cycles; static strength 74.4 MPa | "Creep and Fatigue Life Prediction of Bulk-Polymerized Spliced Acrylic", sec. 2.3 and 4.5, p5-6, p12. https://www.mdpi.com/2075-5309/15/20/3677 | yes | different test: not reversed, not bending, only 1e5 |
| 4 | Cast acrylic creep modulus, 1000 h | NOT FOUND | - | no | not found |
| 4 | Cast acrylic lasting design stress | 5-10 MPa "max. safety stress (up to 40 C)" | PLEXIGLAS technical information, Ref. 211-1, 04/25, p4. https://www.voskunststoffen.nl/files/166151/datasheet%20plexiglas%20XT%20GS.pdf | yes | use 5-10 MPa |
| 4 | same | "continuously imposed design loads should not exceed 1,500 psi (10.4 MPa)" | "Technical information, Cast Acrylic sheet (GP)", p2. https://www.interstateplastics.com/materialspecs/cast-acrylic-product-info-062718.pdf | yes | agrees with the top of that range |
| 5 | Polycarbonate fatigue [none] | 6.89 MPa (1000 psi), "Fatigue Limit, 2.5 MM cycles", ASTM D671 (R not stated on sheet) | "GE Plastics LEXAN 121R Polycarbonate", p1. https://kmac-distribution.com/technical/pdf/lexan-121.pdf | yes | use 6.9 MPa at 2.5e6 |
| 5 | same | 8-10 MPa at R = -1; about 6.5-8.0 at R = 0 (Lexan 223R, 5 Hz; endurance limit in a model, no 1e6 test) | Barriere et al., Polymers 2024, 16(12), 1640, sec. 4.1 (WF). https://mdpi.com/2073-4360/16/12/1640 | yes | supports 7-10 MPa |
| 5 | same, shorter life | About 4500 psi = 31 MPa at about 4.8e5 cycles, tension, 23 C, 5 Hz, R not stated (eye; Lexan 101) | "Product Comparison" Lexan 101 / Makrolon 2405, p14. https://www.ulprospector.com/knowledge/media/2017/10/PE-Makrolon-Lexan-Compare.pdf | yes | still falling at the end of the chart; do not use as a limit |
| 6 | HDPE creep modulus, 1000 h, 23 C [none] | 360 MPa at 2 MPa stress (1 h: 850) ISO 899-1 | "Hostalen CRP 100 RESIST CR orange", p1. https://insights.viztaar.com/wp-content/uploads/2023/02/Polymers_HDPE_HD-Pipe_LyondellBasell_Hostalen_CRP_100_RESIST_CR_orange.pdf | yes | use 360 at 2 MPa |
| 6 | same | 317 MPa (46,000 psi), PE4710; stress not stated | "Engineering Considerations for Temperature Change", PP 814-TN, Table 1, p3. https://www.cpchem.com/sites/default/files/2020-04/PP%20814-TN%20Thermal%20Effects.pdf | yes | 12% below the first: both given. NRC ML14266A208 Table 1 p6 gives 270-400 (https://www.nrc.gov/docs/ML1426/ML14266A208.pdf) |
| 6 | PP homopolymer creep modulus, 1000 h [none] | 660 MPa (1 h: 1300) ISO 899-1; stress not stated | "Hostalen PP H2250 36", p1-2. https://sushengpolymer.com/media/pdf/nfHhZ1_Hostalen-PP-H2250-36.pdf | yes | 660 |
| 6 | same | 4 MPa gives 1% strain after 1000 h = 400 MPa (calc) | "Polypropylene Natural, PPH / PP-DWST Homopolymer", p1. https://xometry.asia/wp-content/uploads/2020/11/Polypropylene-Natural-Data-Sheet.pdf | yes | disagrees by 40%: 400 at 4 MPa is the safer figure, and has a stress |
| 6 | HDPE and PP fatigue | NOT FOUND | - | no | not found |
| 7 | ABS creep modulus, 1000 h [none] | 1500 MPa (1 h: 2200) ISO 899-1, 23 C; stress not stated; short-term 2500 | "ELIX ABS P2H-AT", p1. https://plasticker.de/docs/recybase/39511_1784273878.pdf | yes | use 1500 |
| 7 | ABS fatigue, 1e6-1e7 [none] | NOT FOUND at 1e6. Nearest: 3150 psi = 21.7 MPa at about 1e5; 2100 psi = 14.5 MPa at about 4e5 cycles; tension, 23 C, 5 Hz, R not stated (eye, calc) | "CYCOLAC Resin MG47 - Americas", p10. https://protolabs.com/media/lcwfkxga/cycolac-mg47.pdf | yes | 1e6 must lie below 14.5 MPa; still falling there |
| 8 | Birch plywood expansion in plane [5e-6] | No figure for plywood found. Solid wood: 3.1-4.5e-6 /K along the grain; across it (32.4G+9.9) to (32.4G+18.4)e-6 /K (G = specific gravity) | Wood Handbook ch. 4, p4-17. https://research.fs.usda.gov/download/treesearch/62243.pdf | yes | not found for plywood; 5e-6 is just above the along-grain range, which is plausible for a cross-ply (my inference) |
| 8 | same | "so small, that it can generally be disregarded" (no number) | "Handbook of Finnish Plywood", sec. 3.4, p25. https://koskisen.fi/wp-content/uploads/materials/Handbook-of-Finnish-Plywood.pdf | yes | consistent, no number |
| 8 | Birch plywood specific heat | Wood at 12% moisture: 1600 at 290 K, 1700 at 300 K; dry 1200-1300 J/kgK. Plywood: "Same as solid wood" | Wood Handbook ch. 4, Table 4-8; TenWolde et al. 1988, DOE/OR/21697-1, Table 10, p38, https://www.osti.gov/servlets/purl/6059532 | yes | use 1600-1700 at normal moisture |
| 8 | same | 103+3.90T = 1270 at 298 K (calc) | NIST, p17 (plywood row) | yes | matches dry wood |
| 9 | MDF specific heat [1700] | 1200 J/kgK (authors' judgement from limited data); 397+2.50T = 1140 at 298 K (calc) | DOE/OR/21697-1, p34 and Table 10; NIST, p17 (MDF row) | yes | should be about 1150-1200 by both MDF sources; 1700 only fits solid wood at 12% moisture |
| 9 | MDF expansion [12e-6] | 0.0137 mm/m C = 13.7e-6 /K (tested by NPL). This is an acetylated MDF (MTX) | "Technical Product Guide" (MTX), p8 and p11. https://dlh.com/wp-content/uploads/2024/04/MTX-Product-Guide-V1-0124.pdf | yes | 13.7e-6 for this board (14% above 12e-6); ordinary MDF not found |
| 10 | Glass-epoxy fatigue at 1e6 | 90 MPa amplitude at 1e6 (mean life about 1.1e6), R = -1, tension-compression, up to 5 Hz, room temp.; 70 MPa at 120 C. Strengths: tension 418, compression 342, flexure 475 MPa | "Fatigue Behavior of Woven Glass Fiber-Reinforced Epoxy Laminated Insulation (IEC 60893 EPGC 203) for High-Voltage Applications", Tables 2 and 5, Fig. 7-8 (WF). https://www.mdpi.com/2073-4360/18/14/1690 | yes | 22% of tensile strength (26% of compressive) (calc). Woven glass-epoxy, but the page does not call it G10 or FR4; not a bending test |
| 10 | G10/FR4 Young's modulus [21 GPa] | 3684 / 3116 ksi = 25.4 / 21.5 GPa length / cross (calc) | "Isola FR406 Data Sheet", p2. https://www.epectec.com/downloads/Isola-FR406-Data-Sheet.pdf | yes | 21 confirmed for the cross direction; 25 lengthwise. EPGC 203 above: 24.5 |
| 10 | G10/FR4 Poisson [0.13] | 0.191 / 0.154 length / cross (ASTM D3039) | Isola FR406, p2 | yes | should be 0.15-0.19 |
| 10 | G10/FR4 specific heat [977] | Fit coefficients give 977 J/kgK at 293 K, 999 at 300 K (calc; stated fit error 2%) | "Material Properties: G-10 CR (Fiberglass Epoxy)" (WF). https://trc.nist.gov/cryogenics/materials/G-10%20CR%20Fiberglass%20Epoxy/G10CRFiberglassEpoxy_rev.htm | yes | confirmed |
| 10 | G10/FR4 highest continuous temp. [130 C] | RTI 130 C (UL 796); 140 C "Temperature Index" | Isola FR406, p2; Acculam Epoxyglas G10-FR4, https://www.polymershapes.com/wp-content/uploads/2020/04/Polymershapes_Accurate_DataSheet-Acculam-Epoxyglas-G10-FR4.pdf | yes | confirmed |
| 11 | Silicone conductivity [0.24] | 0.24 W/mK (VDE 0304; 40-70 Shore sheet) | "Technical Data Sheet, Solid Silicone Sheet 40, 50, 60 and 70 Shore" (TYM), p1. https://cdn.shopify.com/s/files/1/1087/2094/files/Silicone_Rubber_Sheet_Data_Sheet.pdf | yes | confirmed (FAA p77: 0.23; Shin-Etsu p9: about 0.2; Electronics Cooling: 0.14) |
| 11 | Silicone specific heat [1400] | 1590 J/kgK | FAA, p77 (SIR) | yes | 1400 lies between the sources |
| 11 | same | 1450 J/kgK (model input, no source given); 1050 J/kgK, cited range 1050-1300 (condensation-cure silicone) | "An Integrated CFD-Machine Learning Framework for Flow Assurance Risk Assessment During Hot Oil Commissioning of Subsea Jumpers", Table 1 (WF), https://www.mdpi.com/1996-1073/19/15/3483 ; "Integrated Computational Material Design for PMC Manufacturing with Trapped Rubber", Table 1 (WF), https://www.mdpi.com/1996-1944/13/17/3825 | yes | opened range 1050-1590; 1400 is acceptable but not pinned down |
| 11 | Silicone expansion [180e-6] | 1.0e-4 per F = 180e-6 /K (calc) | "Parker O-Ring Handbook", Table 2-5, p31 (printed 2-19). https://nfc.arizona.edu/sites/default/files/2022-02/parker_o-ring_handbook.pdf | yes | confirmed |
| 11 | same | 286e-6 /K measured, 30-200 C | MDPI 13/17/3825 above, Table 1 | yes | disagrees by 59%: both given (unfilled-type casting silicone) |
| 11 | Silicone highest continuous temp. [200 C] | "usual high temperature limit, quoted for continuous service, is 200 C"; 150 C indefinitely, 200 C for 10,000 h or more | "Elastomer materials A-Z" (Prepol) (WF), https://www.prepol.com/resources/elastomer-materials-a-to-z/ ; "Characteristic properties of Silicone Rubber Compounds" (Shin-Etsu), p4, https://www.shinetsusilicone-global.com/catalog/pdf/rubber_e.pdf | yes | confirmed; 150 for unlimited life |
| 12 | NBR conductivity [0.24] | 0.24 W/mK at 25 C; 0.25 | "The Thermal Conductivity of Rubbers/Elastomers" (WF), https://www.electronics-cooling.com/2001/11/the-thermal-conductivity-of-rubbers-elastomers/ ; FAA, p75 | yes | confirmed |
| 12 | NBR specific heat [1950] | 1330 J/kgK (density 1345, so a filled compound) | FAA, p75 | yes | 1950 not found; the only opened value is 1330 |
| 12 | NBR expansion [112e-6] | 6.2e-5 per F = 112e-6 /K (calc) | Parker, Table 2-5, p31 | yes | confirmed |
| 12 | NBR highest continuous temp. [100 C] | 115 C "continuous service limits"; 120 C; 121 C | "Material Properties Chart" (Martin's Rubber), p1, https://www.martins-rubber.co.uk/wp-content/uploads/2021/08/material-properties-chart.pdf ; Prepol; Parker, p162 | yes | sources say 115-121; 100 is on the safe side |
| 13 | EPDM conductivity [0.26] | 0.29 W/mK (unfilled, hot disk, ISO 22007-4); 0.20 | "Mechanical and Fire Properties of Multicomponent Flame Retardant EPDM Rubbers Using Aluminum Trihydroxide, Ammonium Polyphosphate, and Polyaniline", Table 6 (WF), https://www.mdpi.com/1996-1944/12/12/1932 ; FAA, p75 | yes | sources disagree by over 10%; 0.26 lies between them |
| 13 | EPDM specific heat [1900] | 2000 J/kgK | FAA, p75 | yes | confirmed (within 5%) |
| 13 | EPDM expansion [160e-6] | 8.9e-5 per F = 160e-6 /K (calc) | Parker, Table 2-5, p31 | yes | confirmed |
| 13 | EPDM highest continuous temp. [110 C] | 121 C; 145 C "continuous service limits"; 150 C peroxide-cured | Parker, p162; Martin's Rubber chart, p1; Prepol | yes | sources say 121-150; 110 is on the safe side |
| 14 | Rubber strain, static [50%] | Shear: "widely accepted design practice to limit the shear strain of elastomeric bearings to 50% of the total elastomer thickness" | "Test Methods for Elastomeric Bearings on Bridges", FHWA-TX-96/1304-2, sec. 3.3.1, p47. https://library.ctr.utexas.edu/digitized/TexasArchive/phase1/1304-2-ctr.pdf | yes | confirmed for SHEAR only |
| 14 | same | Maximum shear deformation T/2 (T = total rubber thickness), AASHTO 14th ed. | "Investigation of the Performance of Elastomeric Bearings on Maryland Concrete Bridges", MD-07-SP608B4L, p33. https://www.roads.maryland.gov/OPR_Research/MD-07-SP608B4L-Performance-of-Elastomeric-Bearings-on-MD-Bridges_Report.pdf | yes | confirms 50% shear |
| 14 | Rubber strain, compression | 15% maximum (DuPont neoprene bearing procedure); an earlier 7% limit, which the Maryland report says was found to have "no rational or scientific basis" | FHWA-TX-96/1304-2, sec. 2.5, p38; MD-07-SP608B4L, p32 | yes | 50% is not supported in compression; 15% is a bearing-load limit |
| 14 | same, springs | Maximum deflection 40% (chloroprene CR70), 35% / 30% (polyurethane) of height | "Design Information for Urelast Springs" (WF). https://www.berger-tools.co.uk/Design_Information_For_Urelast_Springs | yes | maker's maximum; it gives no separate repeated-load limit |
| 14 | Rubber strain, repeated loading [15%] | NOT FOUND as a repeated-loading limit | - | no | not found; the 15% above is for bearing compression, not fatigue |

#### What should change, by the opened sources
- PC/ABS: softening 105 -> 118-130 C (Tg about 125); specific heat 1260 -> 1400-1500.
- ABS specific heat 1260 -> 1400-1500.
- HIPS: HDT at 0.45 MPa 84 -> 93 C (one grade); Tg 100 -> about 92 C.
- MDF specific heat 1700 -> about 1150-1200.
- G10/FR4 Poisson 0.13 -> 0.15-0.19.
- NBR specific heat 1950 has no opened support; the one value read is 1330.
- Rubber 50% applies to shear, not compression.

#### Can be filled in
- Polycarbonate fatigue 6.9 MPa at 2.5e6 (ASTM D671).
- Creep modulus at 1000 h: HDPE 360 MPa at 2 MPa; PP homopolymer 400 MPa at 4 MPa (calc) or 660; ABS 1500; Makrolon 2405 polycarbonate 1900 (276,000 psi, ISO 899-1; UL Prospector comparison above, p2).
- Glass-epoxy fatigue at 1e6, R = -1: 22% of tensile strength.

#### Not found on any opened page
HIPS Poisson; cast acrylic reversed bending fatigue at a stated 1e6 or 1e7 (so 18 MPa is unsupported); cast acrylic creep modulus at 1000 h; HDPE and PP fatigue; ABS fatigue at 1e6; birch plywood's own expansion; ordinary MDF expansion; a rubber strain limit stated for repeated loading.

#### Cautions
- The "fatigue limits" in MDPI 11/10/1818 (ABS 37.3, PC-ABS 45.2 MPa) equal the static break stresses in the same paper, with no cycle count or R. Not used.
- Several sites refused or failed, and were left alone: Material Data Center (expired certificate; PMMA creep), TA Instruments (timeouts; G-10 bending fatigue), NETZSCH (refused; rubber heat data), Firestone (refused; rubber spring strain), Covestro brochure (refused; Bayblend), core.ac.uk and doc.rero.ch (Sonderegger and Niemz 2006, wood panel expansion).
- Data sheets describe one grade each; Xometry, myChem and Susheng are resellers, not makers.

## Metals, how deep a crack starts

A notched part under repeated loads bears what the mean stress over a small depth allows (the line method of Taylor and Susmel), and that depth is twice L = (ΔKth / Δσ0)² / π, pulled to and fro.

L in mm, at 1e5, 1e6 and 1e7 loads, from the lines in Hu, Berto, Hong and Susmel, Int. J. Fatigue 123 (2019) 105, table 1, https://eprints.whiterose.ac.uk/id/eprint/142394/:

| Metal | 1e5 | 1e6 | 1e7 | Falls as N to |
|---|---|---|---|---|
| FeP04 (deep drawing sheet) | 1.39 | 0.69 | 0.34 | -0.30 |
| SAE 1010 hot rolled | 0.95 | 0.52 | 0.28 | -0.27 |
| SAE 1010 cold rolled, thin sheet | 0.34 | 0.16 | 0.08 | -0.32 |
| AISI 304L | 1.66 | 0.78 | 0.37 | -0.33 |
| AISI 416 | 0.48 | 0.15 | 0.04 | -0.51 |
| SAE 1045 | 0.26 | 0.07 | 0.02 | -0.57 |
| 2024-T351 | 0.056 | 0.045 | 0.035 | -0.10 |
| A356-T6 | 0.70 | 0.57 | 0.46 | -0.09 |
| Magnesium AM50 | 0.24 | 0.08 | 0.03 | -0.48 |

- For good: SM41B 0.458, SAE 1045 0.070, 2024-T351 0.100 (Susmel, ECF16, table 1, https://www.gruppofrattura.it/ocs/index.php/esis/ECF16/paper/download/7476/4130); 42CrMo4 0.043 (Santus, Taylor and Benedetti, seen only in a search result).
- ΔKth of steels where it was not measured: 135 / √HV MPa√m to and fro (Atzori, Rigon and Meneghetti), and of Ti-6Al-4V 6.9 to 8.0 (F. Collini, thesis, Padova 2025, eq. 3.47 and table 4.1, https://www.research.unipd.it/bitstream/11577/3548325/2/tesi_Francesco_Collini.pdf).
- Not found: brass, bronze, copper, zinc, ductile iron, die cast A380. They keep 0.2 mm.
- Held against notched bars that were not used for it: MIL-HDBK-5J, twenty of 4130, 4340, 300M, 17-4 PH, 2024, 7075 and Ti-6Al-4V. With each metal's own plain curve, 0.74 to 1.35 of what they bore at a million loads, 0.95 in the middle. 300M and a sharp groove in 7075 come out too strong by that, before what a machined face takes off.

## Printed plastics, how long they last

Fatigue of specimens printed flat and full, pulled along the layers. Highest stress of each load, MPa, the mean of those tested.

| Material | Highest stress, MPa, and loads it lasts | Load ratio | Strength once | Source |
|---|---|---|---|---|
| PLA | 6.7 at 2 million, slope 5.1; 0.1 of the strength, slope 5.5, for 9 in 10 to last | -1 to 0.3, one curve for all | 42.9 | EZE |
| PLA | 32.4: 1.0 to 2.0 thousand; 24.3: 5.4 to 6.9; 16.2: 38 to 49; 10.8: 525 | 0.2 | 54.9 | MAR |
| PETG | 20.4: 12 to 15 thousand; 15.3: 17 to 41; 10.2: 79 to 193 | 0.2 | 32.9 | MAR |
| PETG, lines along the pull | 40: 43 thousand; 30: 98; 20: 186 | 0.4 | 45.6 to 52 | KIM |
| ASA | 61.0 N^-0.152; 8.4 lasts a million | 0.05 | 31.7 | ROD |
| PC | 107 N^-0.247; 3.7 lasts a million | 0.05 | 57.1 | ROD |
| PA12 | 312 N^-0.274; 7.8 lasts a million | 0.05 | 37 | ROD |
| PC-ABS | 77.7 N^-0.197; 5.0 lasts a million | 0.05 | 31.4 | ROD |
| ABS, turned while bent | about 26 at 10 thousand, exponent -0.19 (tested to 25 thousand only) | -1 | 28.1 | YAN |
| PA6, turned while bent | about 43 at 10 thousand, exponent -0.22 (tested to 15 thousand only) | -1 | 50.6 | YAN |

ROD gives the swing of the stress; the highest is that over 0.95. ABS uses ASA's curve and PA6 that of PA12, both the lower. TPU and other plastics, printed, were not found measured: a sixth of the strength at 2 million, slope 5.1, as PLA. No fibre-filled one was found with a curve that could be checked.

What a notch in printed plastic breaks at once by: bars with notches of 0.05 to 3 mm radius, pulled and bent. PLA AHM, ABS NGS; the depth that counts is 2 × 4.6 and 2 × 4.1 mm.

- EZE: Ezeh and Susmel, Int. J. Fatigue 2020, https://doi.org/10.1016/j.ijfatigue.2020.105583
- MAR: Martins et al., Polymers 2024, 16(13), 1868, https://www.mdpi.com/2073-4360/16/13/1868
- KIM: Kim and Huang, J. Compos. Sci. 2021, 5(3), 76, https://www.mdpi.com/2504-477X/5/3/76
- ROD: Rodrigues et al., Polymers 2026, 18(2), 302, https://pmc.ncbi.nlm.nih.gov/articles/PMC12845617/
- YAN: Yankin et al., Micromachines 2023, 14(2), 304, https://pmc.ncbi.nlm.nih.gov/articles/PMC9960376/
- AHM: Ahmed and Susmel 2018, https://eprints.whiterose.ac.uk/id/eprint/123322/
- NGS: Ng and Susmel 2020, https://eprints.whiterose.ac.uk/id/eprint/160440/

## Printed plastics, how strong they are

Printed solid and pulled along the layers, MPa, the mean of each set. Ploceus takes the average of them, not the weakest.

| Material | Measured | Taken |
|---|---|---|
| PLA | 43 lying flat and 52 on edge, both the mean of eight brands (https://pmc.ncbi.nlm.nih.gov/articles/PMC10386515/); 52 to 65 (https://pmc.ncbi.nlm.nih.gov/articles/PMC8125355/); 55 (MAR) | 50 |
| PETG | 54 (https://pmc.ncbi.nlm.nih.gov/articles/PMC13030066/); 46 to 52 (KIM); 33 lying flat, 41 on edge (MAR); 38 to 47 (https://pmc.ncbi.nlm.nih.gov/articles/PMC11548261/) | 45 |
| ABS | 25 (https://pmc.ncbi.nlm.nih.gov/articles/PMC11511427/); 25 (https://pmc.ncbi.nlm.nih.gov/articles/PMC10384234/); 25 to 30 (https://pmc.ncbi.nlm.nih.gov/articles/PMC6514744/); 27 to 30 (https://pmc.ncbi.nlm.nih.gov/articles/PMC13709048/); 28 (YAN); 28.5, over many printers (told in https://pmc.ncbi.nlm.nih.gov/articles/PMC9145829/); 29 (https://pmc.ncbi.nlm.nih.gov/articles/PMC8152243/); 30 (https://pmc.ncbi.nlm.nih.gov/articles/PMC11548261/); 44 to 46 (https://pmc.ncbi.nlm.nih.gov/articles/PMC11509694/) | 30 |
| ASA | 19 (https://pmc.ncbi.nlm.nih.gov/articles/PMC12609661/); 32 (ROD); 44 to 49 solid (https://pmc.ncbi.nlm.nih.gov/articles/PMC9416275/) | 32 |
| PA12 | 37, and 32 and 33 in two sets it lists (ROD) | 34 |
| PA6 | 58 to 72 dry (https://pmc.ncbi.nlm.nih.gov/articles/PMC9919798/) | 50, damp |
| PC | 57, and 62 in a set it lists (ROD) | 0.85 of the moulded one's |

Across the layers: PLA 31, the mean of the eight brands, 0.6 to 0.7 of what they hold along them. ABS and ASA are taken at about the same share, 19 and 21, and PA12 at the share of its data sheet, 26. ABS standing up held 40 to 42 in the set where it held 44 to 46 lying down. That set was printed half hollow. In two more, ABS standing up held 38 where it held 41 lying flat (https://pmc.ncbi.nlm.nih.gov/articles/PMC12349449/), and 17.7 where it held 34 (only the summary could be read, https://www.sciencedirect.com/science/article/pii/S1526612526003336): 0.9, 0.9 and 0.5 of it, too far apart to move ours, 0.63. Nothing measured was found for ASA, and the one paper on nylon 12 could not be opened (doi 10.1007/s40964-026-01594-y). TPU standing up broke at 0.3 of what it held lying down, and at 6.8 of 16.8 MPa in a set it lists (https://pmc.ncbi.nlm.nih.gov/articles/PMC13860620/); ours gives way across the layers at 4.6 MPa, before that.
