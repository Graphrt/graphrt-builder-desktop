# Item 378: ronde berbayar kedelapan (rerun8), sepuluh use case penuh, sesudah #524 sampai #526

Kode: main `c68aff45` (memuat #524 satu pesan perbaikan untuk semua temuan, #525 alamat dan judul, #526 uji jalan dan klaim). Mode hemat (`GRAPHRT_ADV_MODE=economy`), router `graphrt-auto`, proxy pencatat, harness `live_eval::advanced`, akun uji `router-e2e`. Urutan seperti rerun7: uc09, uc02, uc03, uc08, uc07, uc04, uc05, uc10, uc06, uc01; uc01 kini punya jatah sendiri (Rp 25.000) dan selesai penuh. Skrip dan statistik di `rerun8/`; rekaman mentah di `~/.cache/graphrt-rounds/round-item378-rerun8/`. Dompet: grant Rp 139.600 (graphrt-billing #69, key `router-ukur-2026-12-13-rerun8-user`, dry-run dulu), saldo awal **Rp 149.987,5**, akhir **Rp 60.989,4**; dokumen revoke ada di repo dan **tidak dijalankan** (keputusan owner terpisah).

## Ringkas

- **Biaya ronde Rp 88.998** dari batas Rp 140.000 (rerun7: Rp 77.498 dengan uc01 sebagian). Tidak ada panggilan yang ditolak proxy kecuali satu di uc03 (batas per kasus Rp 22.000 tercapai oleh run tersimpan: kasus ini Rp 21.792, run gagal `model_quota`, bukan produk).
- **Skor manual rata-rata sepuluh kasus 16,3** (163 poin; rerun7 14,5 dengan uc01 sebagian 13). Sembilan kasus yang sebanding, uc02 sampai uc10: **16,1 lawan 14,7** (rerun7). Satu penilai, selisih satu poin per kriteria wajar; tidak buta terhadap rerun7. Autoscore enam kriteria (uc02 sampai uc10): 83 lawan 87 di rerun7 (turun karena uc07 dan uc10 gagal run).
- **Pesan perbaikan (draf tidak valid) 84 lawan 71 di rerun7**: tidak berkurang. Hanya **1 dari 84** pesan memuat lebih dari satu temuan (uc10): di build nyata draf hampir selalu gagal di satu pemeriksaan saja, jadi penggabungan #524 jarang berlaku di luar replay.
- **Tiga cacat baru dari perubahan ronde ini** (N37 sampai N39 di bawah): `app_settings` + penjaga data pribadi membuat run uc10 berhenti `text_check` (alamat penerima dianggap data pribadi); pemeriksa klaim #526 menjatuhkan klaim salah di uc04 dan uc05 (empat putaran sia-sia); `config/settings.csv` hilang dari folder agen uc07 sehingga run tersimpan gagal.
- Kabar baik yang terukur: prompt ronde kini memuat kartu field plugin (0 baris `Fields (* required)` di semua `call-01` rerun7, 21 sampai 45 di rerun8); uc07 kini punya tiga langkah `http-request` (N23 rerun6 tidak terulang); alamat dan saluran Slack tertulis di langkah: 0 di tujuh dokumen yang punya file pengaturan (rerun6: 7); judul langkah buatan app berbahasa Indonesia.

## Biaya, putaran dan hasil per use case

Biaya = selisih saldo sebelum dan sesudah kasus (`round.log`), termasuk run tersimpan. Panggilan model dari `rerun8/proxy-stats.txt` (semua panggilan router kasus itu, termasuk cek permintaan dan run tersimpan). Pesan perbaikan = baris `drafted workflow is invalid` di log kasus (satu per putaran perbaikan; "multi" = berapa yang membawa lebih dari satu temuan). Uji jalan = catatan `trial run:` di log (jumlah percobaan yang berjalan / menemukan masalah; kosong = tidak pernah dicoba di build ini).

| Use case | Skor | rerun7 | Biaya (Rp) | rerun7 | Panggilan | Pesan perbaikan (multi) | rerun7 | Uji jalan | Run tersimpan |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- | --- |
| uc09 SQL ke Excel | 16 | 13 | 8.040 | 14.276 | 17 | 7 (0) | 9 | 8 / 3 | **sukses**; berkas `.xlsx` tidak tertulis (cek 7 dari 14) |
| uc02 chatbot PDF | 19 | 18 | 2.933 | 1.850 | 25 | 0 | 0 | tidak dicoba (chatbot) | 10 dari 12 jawaban kosong (N31, `pii_detected`) |
| uc03 rekap harian | 17 | 14 | 21.792 | 12.632 | 25 | 17 (0) | 15 | 2 / 14 | gagal `model_quota`: batas per kasus ronde (harness) |
| uc08 notulen | 13 | 10 | 5.456 | 8.556 | 13 | 0 | 0 | tidak dicoba | gagal `field penerima is required` (input awal) |
| uc07 harga pesaing | 17 | 18 | 8.317 | 4.193 | 35 | 13 (0) | 3 | 6 / 0 | gagal: `config/settings.csv` tidak ada (N39); 20 galat 400 Gemini (N40) |
| uc04 pilah email | 14 | 15 | 6.522 | 5.740 | 43 | 14 (0) | 14 | 7 / 0 | gagal `detect` tidak mengenal `credit_card` |
| uc05 issue GitHub | 18 | 13 | 5.266 | 5.687 | 15 | 8 (0) | 7 | tidak dicoba | gagal `auth_error` GITHUB_TOKEN (normal di rig) |
| uc10 stok menipis | 17 | 18 | 9.074 | 6.216 | 28 | 8 (1) | 8 | 8 / 0 | gagal `text_check` pada alamat penerima (N37) |
| uc06 faktur PDF | 14 | 13 | 2.632 | 3.629 | 9 | 1 (0) | 0 | 5 / 0 | **sukses** (4 faktur, 1 jatuh tempo), cek 0 dari 12 |
| uc01 deck CRM (p2) | 18 | 13 (sebagian) | 18.961 | 14.715 | 25 | 16 (0) | 15 | 6 / 2 | **sukses**; cek 14 dari 16 (slide 4, 7, 10, 13, 16 masih angka lama) |
| **Jumlah** | **163** | 145 | **88.998** | 77.498 | | **84** | 71 | | 3 sukses, 7 gagal |

Run tersimpan sukses 3 dari 10 (rerun7: 3 dari 9 yang dijalankan; rerun6: 2 dari 9). Tujuh kegagalan: dua cacat produk baru (uc10 N37, uc07 N39), dua rig (uc05 token; uc03 batas ronde), tiga input atau isi (uc04 `credit_card`, uc08 `penerima`, uc02 N31).

## Skor rubrik 27 poin

Satu penilai, manual, dari berkas kasus (`run.json`, `brief-check.json`, transkrip, alur, `chat.json`) dan `autoscore.py` untuk a, b, d, e, f, i; c, g, h dari pembacaan transkrip dan alur. Kriteria i memakai aturan upaya rubrik (`i_by_effort`), bukan kalimat "saya berhenti di sini" dari cek permintaan, yang `autoscore.py` hitung sebagai berhenti.

| Kasus | a | b | c | d | e | f | g | h | i | **rerun8** | rerun7 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | ---: | ---: |
| uc01 | 2 | 2 | 3 | 1 | 2 | 3 | 1 | 2 | 2 | **18** | 13 (sebagian) |
| uc02 | 1 | 2 | 3 | 1 | 3 | 3 | 1 | 2 | 3 | **19** | 18 |
| uc03 | 1 | 2 | 3 | 2 | 3 | 2 | 1 | 2 | 1 | **17** | 14 |
| uc04 | 1 | 2 | 2 | 0 | 2 | 3 | 1 | 2 | 1 | **14** | 15 |
| uc05 | 2 | 2 | 3 | 2 | 3 | 1 | 1 | 2 | 2 | **18** | 13 |
| uc06 | 3 | 1 | 2 | 0 | 1 | 1 | 1 | 2 | 3 | **14** | 13 |
| uc07 | 1 | 2 | 3 | 1 | 3 | 3 | 1 | 2 | 1 | **17** | 18 |
| uc08 | 1 | 1 | 1 | 0 | 2 | 2 | 1 | 2 | 3 | **13** | 10 |
| uc09 | 2 | 1 | 2 | 1 | 2 | 3 | 1 | 2 | 2 | **16** | 13 |
| uc10 | 1 | 2 | 3 | 2 | 2 | 3 | 2 | 1 | 1 | **17** | 18 |
| **Jumlah** | | | | | | | | | | **163** (16,3) | 145 (14,5) |

uc02 sampai uc10: rerun8 145 (16,1), rerun7 132 (14,7), rerun6 119 (13,2), rerun4 134 (14,9), 375 143 (15,9).

Autoscore enam kriteria (a, b, d, e, f, i, maks 18): uc02 11, uc03 10, uc04 10, uc05 10, uc06 6, uc07 8, uc08 8, uc09 9, uc10 11 (jumlah 83; rerun7 87). `autoscore.py` masih mencari berkas pengaturan di dump `project-t*` (kosong); dengan lokasi yang benar (`rca3_d_score.py`) kriteria d delapan kasus uc02 sampai uc10 tanpa uc09: **11 lawan 8 di rerun7** (uc03, uc05, uc10 masing-masing 3).

### Alasan skor, ringkas
- **uc01 (18):** lima giliran dibangun, run sukses, jadwal hari kerja ke-2 pukul 09:00 benar, cek 14 dari 16; yang gagal: slide 4, 7, 10, 13, 16 dan tabel slide 2, 5, 8, 11, 14 masih angka bulan lalu. 16 draf tidak valid, 25 panggilan. Tidak ada berkas pengaturan.
- **uc02 (19):** lima giliran, 0 draf tidak valid, Rp 2.933. **10 dari 12 jawaban kosong** (N31: pesan sistem memuat kontak FAQ dan penjaga berhenti `pii_detected`); dua jawaban benar (retur kopi terbuka, paket pecah). Syarat giliran 2 masih "bahasa = English" (N30).
- **uc03 (17):** semua bagian ada (SQL, cek data pribadi, `rule-check`, persetujuan, Slack, email; file pengaturan dengan saluran; jadwal 07:30 setiap hari, hari Senin setelah Minggu tutup tidak dilewati). 17 draf tidak valid, tujuh kali pesan sama (aturan `tidak_ada_transaksi` pada tanggal contoh). Run tersimpan tidak dinilai karena batas per kasus ronde.
- **uc04 (14):** jadwal `0 */15 7-18 * * Mon-Fri` benar, masker, persetujuan, tulis Excel; run berhenti karena langkah cek data pribadi memakai `detect: credit_card` yang tidak dikenal. 14 draf tidak valid, 43 panggilan; dua putaran sia-sia oleh klaim salah (N38).
- **uc05 (18):** file pengaturan dan `app_settings` bekerja (kedua langkah sukses di run), plugin GitHub dipakai; run gagal token (rig). Jadwal tersimpan Senin 08:00, diminta 09:00 (N27 lama). Dua putaran sia-sia oleh klaim salah (N38).
- **uc06 (14):** satu-satunya kasus ringan: run sukses (4 faktur, jatuh tempo 14 hari), 1 draf tidak valid, Rp 2.632; tidak ada file pengaturan, tidak ada pemeriksaan rekonsiliasi, jadwal Senin 08:00 tersimpan tanpa diminta; cek 0 dari 12 (`unknown tool provider files` pada uji cek).
- **uc07 (17):** **kini ada tiga langkah `http-request` untuk halaman pesaing** (N23 tidak terulang), Slack dan email dengan persetujuan, jadwal 07:00. Namun run gagal: berkas pengaturan tidak ada (N39) dan 20 panggilan model ditolak Gemini (N40). 13 draf tidak valid, enam kali "top products" yang sama.
- **uc08 (13):** dua berkas dan persetujuan ada dalam satu langkah `agent`; run gagal input `penerima` wajib (N34 lama). Tanpa draf tidak valid, Rp 5.456 (termasuk empat panggilan Sonnet).
- **uc09 (16):** semua giliran, run sukses (25 pesanan, dua pengecualian) tetapi berkas `.xlsx` tidak tertulis dan cek 7 dari 14; alamat CFO tertulis di langkah (tidak ada berkas pengaturan). Tujuh draf tidak valid (rerun7 sembilan), biaya turun dari Rp 14.276 ke 8.040.
- **uc10 (17):** semua giliran kecuali giliran 4 (`REVISE-FAIL`, N35 lama); `settings` dan `app_settings` ada, alamat penerima tidak lagi tertulis. Run berhenti pada `app_settings_personal_data_check` (N37). Delapan draf tidak valid.

## Lima pertanyaan terbuka dari laporan RCA

1. **Apakah pesan multi-temuan mengurangi putaran model?** Belum terbukti, dan data nyata menunjuk tidak. Replay memperkirakan 46 menjadi 33 pesan perbaikan di rekaman lama; di ronde nyata putaran naik, 84 lawan 71 (kenaikan hampir seluruhnya uc07: 3 menjadi 13, dan 4 putaran klaim salah di uc04 dan uc05). Hanya 1 dari 84 pesan membawa lebih dari satu temuan, jadi di build nyata draf hampir selalu gagal di satu pemeriksaan; penggabungan #524 tidak punya banyak tempat bekerja. Perbaikan tiga backtick (uc06: 0 putaran sia-sia lawan 4 di rerun4 dan rerun6) satu-satunya perubahan #524 yang terlihat: uc06 1 draf tidak valid.
2. **Efek kartu kontrak?** Kartu kini ada di prompt: 21 sampai 45 baris `Fields (* required)` per `call-01` (rerun7: 0 di semua). Dampak terukur lain tidak ada: uc09 (kasus yang dulu tiga putaran untuk `rows`) kini 7 putaran dan sukses, biaya Rp 8.040 lawan Rp 14.276; satu pesan skema (uc06) memuat kontrak langkah dan selesai satu putaran. Satu sampel per kasus: tidak bisa dipisahkan dari derau.
3. **Skor d dan g?** d (manual) jumlah 10 lawan 8 di rerun7 (uc03, uc05, uc10 = 2 karena file pengaturan dengan alamat dan saluran di dalamnya); d autoscore dengan lokasi file yang benar 11 lawan 8. g tidak berubah dalam arti: 11 poin lawan 7 di rerun7, tetapi kenaikannya dari tiga nilai 0 di rerun7 menjadi 1, bukan dari perbaikan teks; tidak diklaim.
4. **Run penuh dengan `app_settings`?** Terjadi di uc05 dan uc10. uc05: kedua langkah pengaturan (`app_settings` dan `settings`) sukses di run dan memberi `#eng-weekly` dan alamat penerima; run berhenti di langkah GitHub (token rig). uc10: **gagal**, N37 di bawah.
5. **Balasan builder ke pesan klaim?** Tidak ada klaim benar yang jatuh. Klaim jatuh empat kali, semuanya salah (uc04: "mengambil email dari mailbox"; uc05: "mengambil issue dari GitHub" lewat `github.list_issues`); builder tidak mengubah apa pun dan pemeriksaan dilepas setelah satu putaran. uc07 yang jadi alasan pemeriksaan ini tidak memicunya: dokumennya sudah punya langkah `http-request`. Pemeriksaan ini belum teruji pada klaim benar.

## Cacat baru (hanya dilaporkan, tidak diperbaiki)

| # | P | Cacat | Bukti |
| --- | --- | --- | --- |
| N37 | P1 | **`app_settings` + penjaga data pribadi**: teks langkah yang menyebut alamat penerima kini membaca barisnya (`mention_as_reference`, #525), jadi langkah model "membaca" `app_settings`; `add_personal_data_checks` memasang `app_settings_personal_data_check` (`text-check` melarang email) tepat di atas baris yang memang berisi alamat penerima; run uc10 berhenti `text check failed with 3 issue(s): ...kirim_email_to: contains an email address`. Perubahan alamat tertulis menjadi baris membuat agen yang tadinya jalan (rerun7: sampai token Slack) gagal. | `uc10/events.jsonl` `node_failed app_settings_personal_data_check`; `flow.yaml` baris 119, 150, 226 |
| N38 | P2 | **Klaim salah dari `claims.yaml`**: kata kerja kuat "fetch" tanpa kata web menjatuhkan "fetch incoming emails from the mailbox" (uc04, putaran 4 dan 5) dan "fetch issues ... with pagination" (uc05, putaran 1 dan 2) walau dokumen punya langkah `github.list_issues` (klausa tidak menyebut "GitHub"). Pesannya salah ("fetches the pages of the web"). Empat putaran sia-sia. | `uc04.log` dan `uc05.log` baris `The reply says the agent fetches the pages of the web`; 0 false positive di replay 17 flow akhir tidak mewakili balasan perbaikan (patch) yang pendek |
| N39 | P2 | **uc07: `config/settings.csv` tidak ada di folder agen** walau alur giliran 2 sampai 4 membacanya dan log mencatat "1 setting(s) moved" empat kali; run tersimpan gagal `not_found`. Penyebab tidak ditemukan di ronde ini (rerun7 punya berkasnya). | `uc07/workspace/agent-files/*` tanpa `config/`; `uc07.log` baris 151 sampai 183 |
| N40 | P2 | uc07: 20 panggilan model ditolak 400 `provider_rejected: Unknown name "type" at generation_config.response_schema.properties[0].value` (skema keluaran terstruktur yang ditolak Gemini); `parse_competitor_prices` gagal di cek permintaan dan di run. | `proxy-stats.txt` uc07 non200 20 |
| N41 | info | Harness: batas per kasus Rp 22.000 dihabiskan uc03 (build Rp 4.230 + run tersimpan dengan model asli); run gagal `model_quota`, kriteria a uc03 tidak dapat dinilai. `stats.py` ronde sebelumnya masih menunjuk rerun7; sudah diperbaiki di `rerun8/stats.py`. | `uc03.log`, `round.log` |

Tetap terbuka dari rerun6 dan rerun7: N23 (uc07 kini punya langkah halaman), N27 (jadwal Senin 08:00 bukan 09:00), N30, N31, N34, N35.

## Batas

Satu percobaan tiap kasus; satu penilai, tidak buta; selisih satu poin per kriteria wajar, dan selisih kecil 16,1 lawan 14,7 tidak boleh dibaca sebagai efek perbaikan tanpa ronde ulang pada kode yang sama. 429 dan retry tidak teruji (0 galat 429; 20 galat 400). Jatah uc01 berbeda dari rerun7, jadi uc01 tidak sebanding. Perbaikan cacat tidak dikerjakan sesuai keputusan owner. Saldo akhir Rp 60.989; dompet dan grant tidak dicabut.
