# Item 378: usulan 2 dari kajian akar masalah (RCA-2)

Usulan 2 dari `REPORT.md`: uji jalan selalu jalan (plugin yang belum terpasang tidak membatalkan seluruh uji) dan klaim model dicocokkan dengan dokumen. Dibuktikan lewat rekaman dulu (replay tanpa model), tanpa ronde berbayar, tanpa menyentuh wallet atau grant.

## 1. Temuan di rekaman

Uji jalan (`dry_run::check`, dijalankan lagi pada flow akhir tiap kasus dengan berkas contohnya, plugin dipasang dari katalog seperti aplikasi) di kode `main`:

| | rerun4 | rerun6 |
| --- | --- | --- |
| berjalan (`ran` atau menemukan masalah) | 4 dari 9 (uc03, uc07, uc09, uc10) | 4 dari 8 (uc03, uc04, uc07, uc10) |
| "nothing to try" (tidak ada langkah `duckdb.query`) | uc02, uc04, uc05, uc06, uc08 | uc02, uc06, uc08 |
| dilewati | | uc05 ("no example file is attached to this agent") |

Angka rerun6 sama dengan yang dicatat kajian ronde (uji jalan jalan di uc03, 04, 07, 10), jadi replay ini mengukur hal yang sama. Dua penyebab di kode:

1. `dry_run::subflow::select` mengembalikan `None` bila tidak ada langkah `duckdb.query` yang tinggal: agen tanpa SQL (pembaca pesan, pengirim, rantai plugin, pengarsip) tidak pernah dicoba walau ada langkah lain yang saling membaca keluaran.
2. Plugin yang tidak bisa dipasang uji (`ui-render` di uc01, dan semua di luar daftar `installable`) atau tidak adanya berkas contoh membatalkan seluruh uji (`Outcome::Skipped`), padahal hanya sebagian langkah yang butuh.

Klaim: uc07 menulis di kalimat pembukanya "fetches the latest price for each competitor product" dan dokumennya hanya `duckdb.query`, `rule-check`, `llm`, kirim; tidak ada langkah yang mengambil halaman. Tidak ada yang membandingkan kalimat itu dengan langkah dokumen.

## 2. Yang diubah (Rust, generik)

| Perubahan | Berkas |
| --- | --- |
| Uji jalan penuh mencoba setiap dokumen yang punya langkah yang bisa dijalankan, bukan hanya yang punya `duckdb.query` | `dry_run/subflow.rs` |
| Tanpa berkas contoh, input `file` dan langkah yang membacanya dikeluarkan, sisanya dicoba (dulu: dilewati seluruhnya) | `dry_run/mod.rs::inputs_for`, `try_the_draft` |
| Plugin yang belum terpasang dan tidak bisa dipasang: langkahnya dan yang membacanya dikeluarkan, sisanya dicoba; orang diberi tahu langkah mana yang belum dicoba (`partly_tried_sentence`). Bila tidak ada yang tersisa, dilewati seperti dulu | `dry_run/mod.rs::try_the_draft` |
| Klaim di kalimat pembuka balasan pertama yang tidak dikerjakan langkah mana pun dikirim balik sekali (soft, waivable, dicatat ke orang bila dilepas). Tabel klaim di `claims.yaml` (kata kerja, kata sasaran, pengecualian berkas atau tabel, jenis langkah, kata nama plugin), klausa per klausa; klausa yang menyebut plugin yang dipakai dokumen ("dari repositori GitHub" dan langkah `github.*`) dianggap terpenuhi | `claims.rs`, `claims.yaml`, `waivers::CLAIM` |

Klaim pertama di tabel: "mengambil halaman web" (`reads_web_pages`). Tabel dibuat agar klaim berikutnya (menulis ke sheet, mengirim) ditambah tanpa kode; yang sudah dijaga oleh `delivery` dan `sheet_write` dari kata permintaan tidak diulang.

## 3. Hasil (replay tanpa model)

`live_eval/rca_replay.rs::rca_trial`: uji jalan pada flow akhir tiap kasus, dan klaim kalimat pembuka balasan pertama (`call-01-reply.txt`) terhadap flow itu.

```
GRAPHRT_RCA_ROUND=~/.cache/graphrt-rounds/round-item378-rerun6 GRAPHRT_UC_DATA=~/.cache/graphrt-rounds/use-case-data \
cargo test --lib agent_builder::live_eval::rca_replay::rca_trial -- --ignored --nocapture
```

| | sebelum | sesudah |
| --- | ---: | ---: |
| rerun4: kasus yang dicoba uji jalan | 4 dari 9 | **7 dari 9** (uc05, uc08 tetap tanpa langkah yang bisa dijalankan) |
| rerun6: kasus yang dicoba uji jalan | 4 dari 8 | **7 dari 8** (uc06 tetap: hanya langkah `code` dan penulisan) |
| rerun6: klaim yang tidak dikerjakan langkah | tidak diperiksa | **1** (uc07, kasus N23 di laporan) |
| rerun4: klaim yang tidak dikerjakan langkah | tidak diperiksa | 0 |
| klaim salah (false positive) pada 17 flow akhir | | 0 |

Yang **tidak** terbukti: target kajian ">= 6 dari 12 kegagalan run tersimpan terdeteksi saat build" tidak tercapai. Uji pada rekaman tidak menemukan masalah di satu pun dari tujuh kasus yang kini dicoba selain yang sudah ditemukan sebelumnya (uc03 dan uc10 rerun4, `text-check`). Kegagalan run tersimpan lain bukan sesuatu yang uji ini bisa lihat: `subject is required` (uc03, uc08) ada pada formulir persetujuan yang di uji jalan diganti langkah yang hanya menjawab "approved" (isian formulir tidak ada), `must be an array, got object` (uc04) pada keluaran plugin IMAP yang dikeluarkan dari uji, `no_entries` (uc07) pada halaman yang tidak diambil (klaim kini menangkapnya), `auth_error` (uc05) pada rahasia yang tidak ada di rig. Stub keluaran plugin dari skema katalog dan formulir dengan nilai bawaan (butir kajian) belum dikerjakan; tanpa itu langkah plugin yang tidak bisa dipasang hanya dikeluarkan, tidak diganti tiruan.

Skor `autoscore.py` tidak berubah oleh usulan ini (ia menilai agen akhir dan hasil run tersimpan; replay tidak mengubahnya).

## 4. Tes

`dry_run/tests.rs`: draf tanpa SQL tetap tanpa uji pada uji lama dan dicoba pada uji penuh; langkah plugin yang dikeluarkan membawa pembacanya; plugin yang tidak bisa dipasang meninggalkan sisanya dicoba dengan kalimat untuk orang (Inggris dan Indonesia); agen tanpa berkas contoh dicoba pada langkah yang tidak membaca berkas. `claims.rs`: klaim tanpa langkah, klaim tentang berkas, klausa berkas yang tidak menyembunyikan klausa halaman (kalimat uc07), plugin yang disebut dan dipakai. fmt, clippy `-D warnings`, `cargo test --lib`.

## 5. Perlu ronde berbayar untuk bukti akhir

- Apakah balasan builder ke pesan klaim ("tambahkan langkah pengambil halaman" atau ubah kalimat) memperbaiki uc07 dan tidak menambah putaran di kasus lain (replay hanya menunjukkan klaim yang akan terkirim).
- Apakah uji jalan yang kini mencakup lebih banyak kasus menemukan masalah pada flow baru (di rekaman ia tidak menemukan yang baru), dan biayanya dalam putaran perbaikan.
- Stub plugin dari skema katalog, formulir persetujuan dengan nilai bawaan dan profil data lokal (butir 1 sampai 3 usulan 2): belum dibuat; bagian yang paling mungkin menangkap kegagalan run tersimpan, dan butuh keputusan privasi untuk profil data.
