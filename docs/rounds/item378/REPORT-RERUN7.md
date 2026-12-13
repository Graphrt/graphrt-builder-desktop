# Item 378: ronde berbayar ketujuh (rerun7), sepuluh use case, sesudah #522

Kode: main `35108fb5` (memuat #522). Mode hemat (`GRAPHRT_ADV_MODE=economy`), router `graphrt-auto`, proxy pencatat, harness `live_eval::advanced`, akun uji `router-e2e`. Urutan: uc09, uc02, uc03, uc08, uc07, uc04, uc05, uc10, uc06, uc01. Skrip dan statistik di `rerun7/` (`round.sh`, `run.sh`, `autoscore.py`, `stats.py`, `round.log`, `proxy-stats.txt`); rekaman mentah di `~/.cache/graphrt-rounds/round-item378-rerun7/`. Dompet dan grant tidak disentuh, tidak ada tambah saldo.

## Ringkas

- **Saldo**: awal Rp 87.886,4, akhir **Rp 10.387,5** (`GET /v1/wallet`). Biaya ronde **Rp 77.498** dari batas Rp 80.000. Tidak ada panggilan yang ditolak proxy.
- **uc09 kini terbangun** (rerun6: 0, gagal dengan delapan draf tidak valid): lima giliran diterapkan; persetujuan buatan app muncul di log (`approval_mend`), draf kedelapan tidak lagi mati di sana. Rp 14.276 (rerun6 Rp 6.129 untuk agen kosong), sembilan draf tidak valid, satu perbaikan dibatalkan karena lebih buruk; cek permintaan 0 dari 13 (langkah `create_workbook`: "unknown tool provider `documents`").
- **uc02**: plugin `pii-mask` tidak lagi hilang (galat berubah), tetapi chat **tetap kosong 12 dari 12** karena penjaga data pribadi berhenti `pii_detected` (2 email dan 1 telepon di pesan sistem: kontak FAQ yang diminta orangnya). Cacat baru N31.
- **uc03 dan uc08**: `subject is required` tidak muncul lagi. uc03 gagal `rule_check: tidak_ada_transaksi` (tanggal contoh), uc08 gagal `field email_penerima is required` (input awal).
- **429 dan `stream_truncated` tidak terjadi** di ronde ini (0 galat 429, satu 402 `confirm_required` pada uc06 dan uc10 yang dikonfirmasi otomatis): retry **belum teruji nyata**, hanya tes unit.
- **uc01 berhenti di giliran 5 dari 5**: sisa batas ronde habis (`insufficient_credit: round cap of the item 374 harness`, bukan produk). Tidak ada run tersimpan, skor uc01 sebagian.
- **Skor manual rata-rata sepuluh kasus 14,5**; uc02 sampai uc10: **14,7** (rerun6 13,2; rerun4 14,9; 375 15,9).

## Biaya dan panggilan per use case

Biaya = selisih saldo sebelum dan sesudah kasus (`round.log`), termasuk run tersimpan. Panggilan dari `proxy-stats.txt`.

| Use case | rerun7 (Rp) | rerun6 | rerun5 | rerun4 | 375 | Panggilan (non-200) | Model |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| uc09 SQL ke Excel | 14.276 | 6.129 | | 15.447 | 9.366 | 24 (0) | Flash 4, Flash-Lite 16, Haiku 2, Opus 2 |
| uc02 chatbot PDF | 1.850 | 1.780 | 2.716 | 3.527 | 8.238 | 8 (0) | Flash 1, Flash-Lite 4, Haiku 3 |
| uc03 rekap harian | 12.632 | 7.423 | 14.342 | 13.016 | 7.894 | 24 (0) | Flash 5, Flash-Lite 16, Haiku 3 |
| uc08 notulen | 8.556 | 4.424 | 2.204 | 4.508 | 4.398 | 12 (0) | Flash 1, Flash-Lite 5, Haiku 3, Opus 3 |
| uc07 harga pesaing | 4.193 | 7.519 | | 9.378 | 3.325 | 11 (0) | Flash 1, Flash-Lite 7, Haiku 3 |
| uc04 pilah email | 5.740 | 5.778 | 12.019 | 6.772 | 5.500 | 45 (0) | Flash 1, Flash-Lite 41, Haiku 3 |
| uc05 issue GitHub | 5.687 | 3.921 | | 4.454 | 1.717 | 19 (0) | Flash 1, Flash-Lite 12, Haiku 6 |
| uc10 stok menipis | 6.216 | 10.837 | | 13.589 | 7.787 | 23 (1 x 402) | Flash 1, Flash-Lite 18, Haiku 3 |
| uc06 faktur PDF | 3.629 | 5.162 | | 5.481 | 5.741 | 17 (1 x 402) | Flash 1, Flash-Lite 12, Haiku 3 |
| uc01 deck CRM (p2) | 14.715 (sebagian) | 9.106 | | 19.882 | 12.034 | 25 (4 x 402, 1 ditolak cap) | Flash 5, Flash-Lite 13, Haiku 2 |
| **Jumlah** | **77.498** | 62.085 | | | | | |

Draf tidak valid dalam log: uc03 15, uc04 14, uc09 9, uc10 8, uc05 7 (jumlah tahap build, bukan pasti per giliran).

## Skor rubrik 27 poin

Satu penilai, manual, dari berkas kasus (`run.json`, `brief-check.json`, transkrip, alur) dan `autoscore.py` untuk a, b, d, e, f, i; c, g, h dari pembacaan transkrip. Selisih satu poin per kriteria wajar. Tidak ada model dipanggil untuk menilai. uc01 hanya terbangun sampai giliran 4 dengan penuh: skornya tidak sebanding.

| Kasus | a | b | c | d | e | f | g | h | i | **rerun7** | rerun6 | rerun5 | rerun4 | 375 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | ---: | ---: | ---: | ---: | ---: |
| uc01 (sebagian) | 1 | 2 | 3 | 1 | 2 | 2 | 1 | 1 | 0 | **13** | 16 | | 16* | 23 |
| uc02 | 1 | 2 | 3 | 1 | 3 | 3 | 0 | 2 | 3 | **18** | 17 | 16 | 13 | 19 |
| uc03 | 1 | 1 | 3 | 1 | 3 | 2 | 1 | 1 | 1 | **14** | 17 | | 16 | 16 |
| uc04 | 1 | 2 | 2 | 1 | 3 | 3 | 1 | 1 | 1 | **15** | 13 | 13 | 12 | 7 |
| uc05 | 2 | 2 | 2 | 1 | 2 | 1 | 1 | 1 | 1 | **13** | 13 | | 14 | 16 |
| uc06 | 3 | 1 | 2 | 0 | 1 | 1 | 1 | 2 | 2 | **13** | 15 | | 16 | 13 |
| uc07 | 3 | 2 | 2 | 1 | 3 | 3 | 1 | 1 | 2 | **18** | 14 | | 14 | 19 |
| uc08 | 1 | 0 | 1 | 0 | 1 | 3 | 0 | 2 | 2 | **10** | 12 | 12 | 14 | 17 |
| uc09 | 2 | 1 | 1 | 1 | 2 | 3 | 0 | 2 | 1 | **13** | 0 | | 17 | 17 |
| uc10 | 2 | 2 | 3 | 1 | 3 | 3 | 1 | 2 | 1 | **18** | 18 | | 18 | 19 |
| **Jumlah** | | | | | | | | | | **145** (rata-rata 14,5) | 135 (13,5) | | | |

\* uc01 rerun4 sementara. uc02 sampai uc10: rerun7 132 (14,7), rerun6 119 (13,2), rerun4 134 (14,9), 375 143 (15,9).

Autoscore enam kriteria (a, b, d, e, f, i, maks 18): uc02 10, uc03 10, uc04 11, uc05 9, uc06 7, uc07 13, uc08 6, uc09 9, uc10 12 (uc01 tidak dihitung). Manual enam kriteria kasus yang sama: uc02 12, uc03 10, uc04 11, uc05 9, uc06 7, uc07 14, uc08 7, uc09 9, uc10 12; selisih paling besar 2 poin (uc02: manual memberi d=1 untuk berkas atur dan c lebih tinggi). Catatan alat lama tetap: butir "tak bisa dicek" (uc09 12 dari 13) membuat b otomatis 0.

### Alasan skor, ringkas
- **uc09 (13):** semua lima giliran dibangun (kueri per kanal, tiga langkah kode, `human-input` persetujuan bila cek gagal, input `month`, jadwal hari kerja ke-3 pukul 08:00 `0 0 8 W#3 * *`). Run tersimpan sukses tetapi cek permintaan 0 dari 13 (`create_workbook`: provider `documents` tidak dikenal), jadi berkas Excel tidak terbukti. Sembilan draf tidak valid.
- **uc02 (18):** lima giliran, tanpa draf tidak valid, Rp 1.850. Namun jawaban chat kosong 12/12 (N31). Syarat giliran 2 masih "bahasa = English" (N30 lama).
- **uc03 (14):** cek data pribadi, persetujuan, Slack dan email ada; jadwal 07:30 tersimpan; run tersimpan berhenti `rule_check tidak_ada_transaksi` (tanggal 2026-12-11 tanpa transaksi di berkas contoh, bukan kesalahan subjek). 15 draf tidak valid, cek 5 dari 12.
- **uc04 (15):** jadwal `0 */15 7-18 * * Mon-Fri` benar, masker dan persetujuan ada, cek 8 dari 11; run berhenti `Give exactly one of text or structured` pada item 0; 14 draf tidak valid, 45 panggilan.
- **uc05 (13):** `auth_error` token (normal di rig); giliran 4 `REVISE-FAIL` (builder bertanya, bukan memperbaiki langkah terputus); cek akhir 10 dari 11 sesudah perbaikan; jadwal Senin 08:00 (diminta 09:00, N27).
- **uc06 (13):** run tersimpan sukses; cek 6 dari 12; tidak ada berkas atur; jadwal Senin 08:00 tersimpan tanpa diminta.
- **uc07 (18):** run sukses, cek 6 dari 9, jadwal 07:00 benar. Belum diperiksa ulang apakah ada langkah baca halaman (N23 tidak diperbaiki).
- **uc08 (10):** dua berkas dan persetujuan ada, tetapi run gagal `field email_penerima is required` dan cek 0 dari 8; subjek tidak lagi masalah (didukung perbaikan #522).
- **uc10 (18):** semua giliran, jadwal Senin sampai Sabtu 07:00, run berhenti `auth_error` token Slack (normal), cek 6 dari 10.
- **uc01 (13, sebagian):** empat giliran dibangun; giliran 5 dan run tersimpan tidak dijalankan karena cap ronde.

## Hasil perbaikan #522 di ronde nyata

| Perbaikan | Hasil |
| --- | --- |
| N20 persetujuan buatan app | Terbukti: uc09 melewati batas draf; log "an approval was added before step `export_summary_sheet`". Build sukses. |
| N21 `pii-mask` terpasang | Sebagian: "not installed" hilang, tetapi chat uc02 tetap kosong oleh `pii_detected` (N31). |
| N22 subjek email | Terbukti untuk uc03 dan uc08 (tidak ada `subject is required`); kegagalan run sekarang oleh sebab lain. |
| N24, N25 retry 429 dan truncation | Tidak teruji: tidak ada 429 atau stream terpotong di ronde ini. |

## Cacat baru (hanya dilaporkan, tidak diperbaiki)

| # | P | Cacat | Bukti |
| --- | --- | --- | --- |
| N31 | P1 | **Chat uc02 kosong 12/12 oleh `pii_detected`**: pesan sistem chatbot memuat kontak FAQ (2 email, 1 telepon) yang diminta pelanggan, penjaga berhenti `the model input holds 3 personal value(s)`; `literal_contacts` hanya menangani langkah `llm` tertentu, bukan prompt chatbot. | `uc02.log` baris "could not answer", `chat.json` |
| N32 | P2 | uc09: langkah `create_workbook` memakai provider `documents` yang tidak ada di app; berkas Excel tidak terbukti; satu perbaikan dibatalkan karena lebih buruk. | `uc09.log`, `brief-check.json` |
| N33 | P2 | uc03 15 dan uc04 14 draf tidak valid dalam satu build; uc04 gagal `Give exactly one of text or structured`. | `uc03.log`, `uc04.log`, `run.json` |
| N34 | P2 | uc08: input awal `email_penerima` wajib tetapi run uji tidak mengisinya (cek 0 dari 8). | `uc08/run.json` |
| N35 | P3 | uc05 giliran 4: builder balik bertanya ("Would you like...") bukan memperbaiki langkah terputus. | `uc05.log` REVISE-FAIL |
| N36 | info | Harness: cap ronde menghentikan uc01 di giliran 5 karena uc01 dijalankan terakhir; untuk ronde berikut uc01 perlu jatah sendiri. | `uc01.log` STOP-OUT-OF-CREDIT |

Tetap terbuka dari rerun6: N23, N26 sampai N30 (tidak disentuh).

## Batas

Satu percobaan tiap kasus; satu penilai, selisih satu poin per kriteria wajar. Retry 429 belum teruji nyata. Saldo akhir Rp 10.387; tidak ada ronde tambahan. Perbaikan cacat baru tidak dikerjakan sesuai keputusan owner.
