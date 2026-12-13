# Item 378: ronde berbayar keenam (rerun6), sepuluh use case penuh, sesudah #518, #519 dan #520

Kode: main `01c03326` (memuat #518, #519, #520); binary tes dibangun dari commit itu. Mode hemat (`GRAPHRT_ADV_MODE=economy`), router `graphrt-auto`, proxy pencatat di depan `api.graphrt.com`, harness `live_eval::advanced`, akun uji `router-e2e`. Skrip di `rerun6/` (`round.sh`, `round2.sh`, `run.sh`, `autoscore.py`, `stats.py`, `round.log`, `proxy-stats.txt`). Rekaman mentah: `~/.cache/graphrt-rounds/round-item378-rerun6/` (`raw/<uc>/`, `proxy.jsonl`, `<uc>.log`; percobaan pertama uc02 dan uc07 ada di `raw/<uc>-try1/` dan `<uc>-try1.log`).

## Ringkas

- **Saldo**: awal Rp 149.971,6 (`GET /v1/wallet`, nol panggilan model), akhir **Rp 87.886,4**. Biaya ronde **Rp 62.085** dari batas Rp 140.000. Dompet dan grant tidak disentuh, tidak ada tambah saldo. Proxy menjaga batas total, tidak ada panggilan yang ditolak proxy.
- **uc01 selesai** untuk pertama kalinya (build 240 dtk, 21 panggilan, Rp 9.106, run tersimpan sukses 11 dtk). Proses background tidak mati: ronde dijalankan dengan `setsid nohup` dan dipantau tiap menit (round.sh, proxy, harness); tidak ada kematian diam-diam. Penyebab uc01 mati di rerun4 adalah proses ikut mati bersama sesi, bukan produk.
- **Sembilan kasus lain dijalankan**; tiga gagal dibangun atau dipanggil oleh router, bukan oleh produk: uc02 dan uc07 kena galat router di percobaan pertama (`provider_rate_limited` di panggilan pertama uc02, `stream_truncated` di uc07), diulang sekali dengan batas total yang sama dan selesai. uc09 gagal di giliran 1 oleh produk (delapan draf tidak valid), tidak diulang.
- **Skor manual (27 poin)**: uc01 16, uc02 17, uc03 17, uc04 13, uc05 13, uc06 15, uc07 14, uc08 12, uc09 0, uc10 18. Rata-rata sepuluh kasus **13,5**; uc02 sampai uc10 rata-rata 13,2 (tanpa uc09: 14,9). Rerun4: 14,9 (uc02 sampai uc10), ronde 375: 15,9. Dibanding rerun4: naik uc02 (+4), uc03 (+1), uc04 (+1); sama uc01, uc07, uc10; turun uc05 (-1), uc06 (-1), uc08 (-2), uc09 (-17).
- **Terbukti**: N14 (uc08 tidak lagi `tool_not_found: unknown tool provider excel-csv`; kini gagal di langkah lain), N13 tidak muncul (uc04 tidak lagi berhenti `pii_detected` dari kotak surat bersama; kini gagal lebih dulu pada bentuk data), N15 **tidak terbukti** (uc01 giliran 2 hilang karena galat router dan cek permintaan tidak memuat butir "hanya merek Aurora Run").
- **Cacat baru** (hanya dilaporkan, tidak diperbaiki): N20 sampai N30 di bawah. Yang terbesar: uc09 gagal dibangun (N20), chatbot uc02 tidak menjawab satu pun dari 12 pertanyaan karena plugin Pii Mask tidak terpasang (N21), dua agen email gagal saat run tersimpan karena `subject` kosong (N22), agen harga pesaing tidak punya langkah membaca halaman (N23).

## Biaya dan panggilan per use case

Biaya = selisih saldo router sebelum dan sesudah kasus (`round.log`), termasuk run tersimpan. Panggilan dari `proxy.jsonl` (`proxy-stats.txt`): build, cek, run, chat.

| Use case | Biaya rerun6 (Rp) | rerun5 (Rp) | rerun4 (Rp) | 375 (Rp) | Panggilan proxy (non-200) | Model yang menjawab |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| uc01 deck CRM (p2) | 9.106 | | 19.882 (ulang) | 12.034 (374) | 21 (1 x 429) | Flash 1, Flash-Lite 17, Haiku 2 |
| uc02 chatbot PDF | 1.780 (percobaan 1: 0) | 2.716 | 3.527 | 8.238 | 8 (+1 x 429 di percobaan 1) | Flash 1, Flash-Lite 4, Haiku 3 |
| uc03 rekap harian | 7.423 | 14.342 (giliran 1) | 13.016 | 7.894 | 19 | Flash 1, Flash-Lite 14, Haiku 4 |
| uc04 pilah email | 5.778 | 12.019 | 6.772 | 5.500 | 14 | Flash 1, Flash-Lite 10, Haiku 3 |
| uc05 issue GitHub | 3.921 | | 4.454 | 1.717 | 10 | Flash 1, Flash-Lite 6, Haiku 3 |
| uc06 faktur PDF | 5.162 | | 5.481 | 5.741 | 14 | Flash 2, Flash-Lite 11, Haiku 1 |
| uc07 harga pesaing | 4.822 + 2.697 (percobaan 1, `stream_truncated`) = 7.519 | | 9.378 | 3.325 | 21 (+3 di percobaan 1) | Flash 1, Flash-Lite 17, Haiku 3 |
| uc08 notulen | 4.424 | 2.204 | 4.508 | 4.398 | 13 | Flash 1, Flash-Lite 5, Haiku 3, Sonnet 4 |
| uc09 SQL ke Excel | 6.129 | | 15.447 | 9.366 | 9 | Flash 6, Flash-Lite 3 |
| uc10 stok menipis | 10.837 | | 13.589 | 7.787 | 27 | Flash 4, Flash-Lite 20, Haiku 3 |
| **Jumlah ronde** | **62.085** | | 106.646 (tanpa uc01 yang mati) | | | |

Catatan: angka rerun4 dari `REPORT.md` folder ini; 375 dari `docs/rounds/item375/REPORT.md`. Jumlah rerun6 sudah termasuk Rp 2.697 yang hilang di percobaan pertama uc07. Router meminta konfirmasi (`402 confirm_required`) di panggilan pertama tiap kasus dan harness mengonfirmasi otomatis; tidak terhitung di kolom non-200. Saldo tidak pernah di bawah Rp 87.800, jauh dari batas Rp 140.000.

## Skor rubrik 27 poin (manual)

Kriteria dari `fixtures/use-cases/rubrics.json`; uc01 dinilai dengan kriteria umum rubrik yang sama (kasus p2 laporan ronde 33). Tidak ada model yang dipanggil untuk menilai. Pembanding: angka manual yang dikomit di `REPORT.md` (rerun4), `REPORT-RERUN5.md` dan 375.

| Kriteria | uc01 | uc02 | uc03 | uc04 | uc05 | uc06 | uc07 | uc08 | uc09 | uc10 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| a valid dan jalan | 2 | 1 | 1 | 1 | 2 | 3 | 1 | 1 | 0 | 1 |
| b persyaratan | 1 | 2 | 2 | 1 | 2 | 2 | 1 | 2 | 0 | 2 |
| c plugin bawaan | 3 | 3 | 3 | 2 | 2 | 2 | 1 | 1 | 0 | 3 |
| d config terpisah | 1 | 1 | 1 | 1 | 1 | 0 | 2 | 0 | 0 | 2 |
| e approval dan QC | 2 | 2 | 3 | 2 | 2 | 1 | 2 | 1 | 0 | 3 |
| f jadwal dan input | 3 | 3 | 2 | 2 | 1 | 2 | 3 | 2 | 0 | 3 |
| g teks pengguna | 1 | 0 | 1 | 1 | 1 | 2 | 1 | 1 | 0 | 1 |
| h giliran dan koreksi | 1 | 2 | 2 | 2 | 1 | 2 | 1 | 2 | 0 | 2 |
| i kegagalan builder | 2 | 3 | 2 | 1 | 1 | 1 | 2 | 2 | 0 | 1 |
| **Jumlah rerun6** | **16** | **17** | **17** | **13** | **13** | **15** | **14** | **12** | **0** | **18** |
| Jumlah rerun4 | 16* | 13 | 16 | 12 | 14 | 16 | 14 | 14 | 17 | 18 |
| Jumlah rerun5 | | 16 | | 13 | | | | 12 | | |
| Jumlah 375 | 23 (ronde 33) | 19 | 16 | 7 | 16 | 13 | 19 | 17 | 17 | 19 |
| Selisih terhadap rerun4 | 0 | +4 | +1 | +1 | -1 | -1 | 0 | -2 | -17 | 0 |
| Selisih terhadap 375 | -7 | -2 | +1 | +6 | -3 | +2 | -5 | -5 | -17 | -1 |

\* uc01 rerun4 sementara (run tersimpan ditolak proxy). Total rerun6 135 dari 270 (rata-rata 13,5); uc02 sampai uc10: 119 dari 243 (13,2), rerun4 134 (14,9), 375 143 (15,9). Tanpa uc09 (build gagal): 14,9 untuk delapan kasus, sama dengan rerun4 uc02 sampai uc10 yang dihitung penuh.

### Alasan skor, ringkas
- **uc01 (16):** build 240 dtk, run tersimpan sukses dengan persetujuan sebelum simpan dan jadwal hari kerja ke-2 pukul 08:00 yang benar (`0 0 8 W#2 * *`). **Giliran 2 hilang**: panggilan builder kena 429 `provider_rate_limited` dan tidak diulang, jadi hitung pelanggan per segmen, pemisahan data pribadi dari CSV, urutan kampanye menurut CTR dan "hanya merek Aurora Run" tidak pernah dibangun; cek permintaan 11 dari 16 tidak memuat butir giliran 2 (N15 belum terbukti). Ada nominal "45043.47" tanpa pemisah ribuan di slide 2, slide 1 masih "September 2026", ringkasan menyebut GMV "IDR 17,271,426,368,980.94" campur mata uang. Uji coba dilewati ("ui-render is not installed").
- **uc02 (17):** percobaan 1 gagal di router (0 rupiah). Percobaan 2: lima giliran dibangun, **termasuk giliran 3** (masker data pribadi dengan dua langkah `pii-mask`, aturan medis di prompt) yang gagal di rerun5; knowledge-retrieval dari tiga PDF dan question-classifier; Rp 1.780, delapan panggilan, tanpa draf tidak valid. Tetapi **12 dari 12 jawaban chat kosong**: "the bot ... could not answer: this agent needs plugins that are not installed: Pii Mask" (N21), sehingga g = 0 dan a = 1. Syarat giliran 2 tertulis "bahasa = English" (bukan Indonesia atau Inggris menurut pelanggan, N30).
- **uc03 (17):** cek data pribadi, rule-check duplikat, persetujuan, Slack dan email semua ada; jadwal 07:30 tersimpan. Run tersimpan gagal `invalid_input: subject is required` di langkah email (N22). Cek permintaan 9 dari 11: daftar tiga produk terlaris tidak muncul dan hasil tidak menyebut Slack/#penjualan-harian. Jadwal berlaku tiap hari (`0 30 7 * * *`), Senin sesudah Minggu tutup tidak dilewati (N29). Satu perbaikan terakhir dibatalkan karena lebih buruk.
- **uc04 (13):** semua lima giliran diterapkan, jadwal `0 */15 7-18 * * Mon-Fri` benar, ada masker telepon dan kartu (`pii-mask.mask`), persetujuan manusia dan `excel-csv.write` ke sheet; **tidak lagi berhenti `pii_detected`** (N13 tak muncul). Tetapi giliran 5 (ganti ke IMAP) membuat run tersimpan gagal `iterator parse_emails.data must be an array, got object` dan cek 5 dari 12; sebelas draf tidak valid, app berhenti.
- **uc05 (13):** run gagal `auth_error` karena token tidak ada di rig (normal). Jadwal tersimpan Senin 08:00, bukan 09:00; peringatan muncul tiga kali dan tidak diperbaiki (N27). Cek 6 dari 8: pengiriman Slack dan email tidak terbukti (pengaturan `config/settings.csv`, tanpa langkah email yang terlihat).
- **uc06 (15):** satu-satunya kasus dengan run tersimpan sukses (4 faktur, berkas Excel dengan sheet ringkasan dan jatuh tempo, persetujuan sebelum tulis). Cek permintaan 0 dari 10 ("unknown tool provider `files`" saat uji coba, lima draf tidak valid, app berhenti). Tidak ada file pengaturan; jadwal Senin 08:00 tersimpan walau tidak diminta.
- **uc07 (14):** percobaan 1 kena `stream_truncated` router tetapi tetap menagih Rp 2.697. Percobaan 2: lima giliran diterapkan, ambang 5% dari `config/settings.csv`, Slack #pricing dan email dengan persetujuan, jadwal 07:00 benar. Namun **alur tidak punya langkah mengambil atau membaca halaman pesaing**, hanya DuckDB atas CSV (N23); run tersimpan gagal `no_entries` dan cek 0 dari 10 ("tak bisa dicek").
- **uc08 (12):** dua berkas, persetujuan sebelum email dan tanda "final" dibangun (lima giliran, tanpa draf tidak valid, Rp 4.424, termasuk empat panggilan Sonnet). Seluruh pekerjaan di satu langkah `agent`; aturan privasi hanya di prompt; tidak ada file pengaturan. Run gagal `subject is required` (N22). Cek 5 dari 6 (judul bagian berbeda).
- **uc09 (0):** giliran 1 gagal dibangun setelah delapan draf tidak valid (tiga berkas contoh tanpa input `file`, sintaks `message` rule, "top products" tanpa query, grounding atas daftar entitas, lalu langkah tulis Excel tanpa persetujuan); build berakhir "BUILD-FAIL". Tidak ada agen, tidak ada giliran lain (N20). Rerun4 mendapat 17.
- **uc10 (18):** semua lima giliran: daftar menipis, MENDESAK, tak kirim bila kosong, Senin sampai Sabtu 07:00, Slack dan email, draf email supplier per supplier dengan persetujuan, `config/settings.csv` berisi aturan dan jam. Run tersimpan gagal `text_check` (46 isu: kolom `email_supplier` dianggap alamat email, N28), 16 draf tidak valid dan 25 panggilan; peringatan jadwal palsu muncul lagi.

## Dua penilai: manual lawan `autoscore.py`

`rerun6/autoscore.py` (tanpa model) menilai a, b, d, e, f, i; jumlah enam kriteria (maks 18):

| Kasus | Otomatis | Manual (a+b+d+e+f+i) | Catatan selisih |
| --- | --- | --- | --- |
| uc01 | tidak dihitung (folder `p2-a1`, skrip mencari `uc01-a1`) | 11 | |
| uc02 | 14 | 12 | otomatis a=1 benar, b=3 (5/5 butir) vs manual 2: butir cek tidak memuat jawaban; e otomatis 3 (pii) vs manual 2 (aturan medis hanya prompt) |
| uc03 | 12 | 11 | f otomatis 3, manual 2 (Senin tutup tak dibangun) |
| uc04 | 10 | 8 | e otomatis 3, manual 2; f otomatis 3, manual 2 |
| uc05 | 8 | 9 | otomatis a=2 menghukum token, manual sama |
| uc06 | 6 | 9 | b otomatis 0 (9 butir tak bisa dicek), manual 2 |
| uc07 | 10 | 11 | |
| uc08 | 9 | 8 | |
| uc09 | 6 | 0 | otomatis memberi e=1, f=3, i=2 untuk agen yang tidak ada |
| uc10 | 11 | 12 | |

Selisih paling banyak 3 poin per kasus (uc06 karena butir "tak bisa dicek"; uc09 karena folder agen tidak ada). Usulan lama tetap berlaku: tandai "tak bisa dicek" kosong, dan skor 0 untuk semua kriteria bila giliran 1 tidak menghasilkan agen. Perbaikan alat tidak dikerjakan di PR ini.

## Cacat baru (hanya dilaporkan, tidak diperbaiki)

Nomor lanjut dari N19 di `REPORT-RERUN5.md`.

| # | P | Cacat | Bukti | Akibat |
| --- | --- | --- | --- | --- |
| N20 | P1 | **uc09 gagal dibangun di giliran 1** setelah delapan draf tidak valid (tidak ada input `file` untuk tiga berkas contoh, sintaks `message` rule, bagian "top products" tanpa query, grounding atas daftar entitas, lalu langkah tulis Excel tanpa persetujuan); build berhenti "BUILD-FAIL" dan seluruh kasus kosong. Rerun4 membangun uc09 (17). Rp 6.129. | `uc09.log` attempt 1 sampai 8, `raw/uc09/.../turn1-BUILD-FAIL.txt` | Kasus 0 dari 27 |
| N21 | P1 | **Chatbot yang diberi `pii-mask` tidak bisa menjawab**: setelah giliran 3 chatbot memakai plugin Pii Mask, tidak terpasang, dan 12 dari 12 pertanyaan dijawab kosong ("could not answer: this agent needs plugins that are not installed: Pii Mask"). Uji coba dilewati ("no example file") sehingga tidak ada yang memasang plugin. Belum diselidiki apakah di app orang diminta memasang; di harness jelas tidak. | `uc02.log` baris "could not answer", `chat.json` | Rubrik g = 0; kasus yang di rerun5 terjawab 12 dari 12 kini kosong |
| N22 | P1 | **Langkah email tanpa `subject`**: run tersimpan uc03 dan uc08 berhenti `invalid_input: subject is required` di `email.send_email` setelah persetujuan; kedua agen sudah menyetujui draf dan teksnya baik. Dua dari sepuluh kasus. | uc03 dan uc08 `run.json` | Run tersimpan gagal tanpa kesalahan di data |
| N23 | P1 | **Agen harga pesaing tidak punya langkah mengambil halaman**: uc07 hanya membaca CSV lewat DuckDB lalu memanggil model, padahal giliran 1 dan 4 menyatakan halaman diambil; run gagal `no_entries`, cek 0 dari 10 "tak bisa dicek". | uc07 `flow.yaml`, `brief-check.json` | Agen tidak membandingkan harga sama sekali |
| N24 | P2 | **Galat router `provider_rate_limited` (429) tidak diulang oleh builder**: uc01 giliran 2 hilang (hitung segmen, data pribadi, urutan CTR, hanya Aurora Run), uc02 percobaan 1 gagal di panggilan pertama. Cek permintaan tidak memuat butir giliran yang hilang (N15 belum terbukti). | `uc01.log` TURN 2 FAILED, `uc02-try1.log`, `proxy.jsonl` | Giliran hilang diam-diam, harus diulang manual |
| N25 | P2 | **`stream_truncated` ditagih Rp 2.697** walau pesan builder bilang "Your credit was not used" (uc07 percobaan 1: dua panggilan sukses lalu aliran terputus, `BUILD-METER spent 2349`, saldo turun Rp 2.697). | `uc07-try1.log`, `wallet-before/after-uc07-try1.txt` | Pesan salah dan uang hilang tanpa agen |
| N26 | P2 | **uc04 giliran 5 mematahkan agen**: ganti sumber ke IMAP; run gagal `iterator parse_emails.data must be an array, got object`; sebelas draf tidak valid dan app berhenti, cek 5 dari 12. | `uc04.log`, `run.json` | Agen tidak bisa jalan |
| N27 | P2 | **uc05 jadwal Senin 08:00, bukan 09:00**, peringatan "tidak sama" muncul tiga kali dan tidak diperbaiki; tidak ada langkah email terlihat oleh cek. (N6 muncul lagi.) | uc05 transcript giliran 2 sampai 4 | Agen berjalan jam salah |
| N28 | P2 | **uc10: `text_check` menahan alamat supplier yang memang perlu** (46 isu `email_supplier`) sehingga run gagal; 16 draf tidak valid, 25 panggilan, Rp 10.837; peringatan jadwal palsu "setiap hari 07:00" muncul lagi (N7). | uc10 `run.json`, transcript giliran 4 sampai 5 | Run tersimpan gagal |
| N29 | P3 | **uc03 Senin sesudah Minggu tutup tidak dilewati**; daftar tiga produk terlaris tidak muncul di hasil; Slack #penjualan-harian tidak disebut oleh hasil. | uc03 `brief-check.json`, jadwal `0 30 7 * * *` | Persyaratan hilang |
| N30 | P3 | **Syarat tercatat salah**: uc02 giliran 2 menulis "bahasa = English" untuk aturan "bahasa pelanggan, Indonesia atau Inggris" (sama dengan rerun5). | uc02 transcript giliran 2 | Catatan syarat menyesatkan |

## Perbandingan N13 sampai N15 dengan rerun5

| # | Rerun5 | Rerun6 |
| --- | --- | --- |
| N13 (kotak surat di prompt sistem, `pii_guard`) | uc04 gagal `pii_detected` | tak muncul; uc04 gagal oleh sebab lain (N26) |
| N14 (`excel-csv/*` tak terpasang saat run) | uc08 `tool_not_found` | tak muncul; uc08 gagal di langkah email (N22) |
| N15 (giliran gagal tak muncul di cek) | uc02 giliran 3 | uc02 giliran 3 kini terbangun; uc01 giliran 2 hilang karena router dan tetap tak ada di cek; belum terbukti |

## Batas dan hal yang tidak dilakukan

- Satu percobaan tiap kasus (uc02 dan uc07 dua kali karena galat router di percobaan pertama); skor manual, satu penilai; selisih satu poin per kriteria wajar. Tidak ada model yang dipanggil untuk menilai.
- uc01 dinilai dengan rubrik umum; tidak ada fakta `expected/uc01-facts.json`, jadi g memakai cek permintaan dan hasil run.
- Batas per kasus Rp 22.000 (uc01 Rp 25.000) dan batas total Rp 140.000 tidak dilewati; proxy tidak menolak panggilan. Dompet dan grant tidak disentuh; angka saldo dari `round.log`, `wallet-*.txt` dan satu `GET /v1/wallet` sesudah ronde.
- Cacat hanya dilaporkan; tidak ada perbaikan kode di PR ini.
