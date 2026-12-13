# Item 378: usulan 1 dari kajian akar masalah (RCA-1)

Usulan 1 dari `REPORT.md` kajian akar masalah: kontrak langkah plugin di prompt, kesalahan mekanis dibetulkan aplikasi sendiri, semua temuan validasi dalam satu pesan perbaikan. Owner: dibuktikan lewat rekaman dulu (replay tanpa model), tanpa ronde berbayar, tanpa menyentuh wallet atau grant.

## 1. Temuan yang mengubah usulan: kontrak di prompt sudah ada di aplikasi, rekaman tidak memilikinya

Di 27 `call-01.json` rerun4 sampai rerun6 jumlah baris `Fields (* required)` di prompt = **0**, dan semua langkah plugin yang belum terpasang hanya berjudul (`excel-csv.write` (Write a table)). Penyebabnya bukan prompt aplikasi tetapi harness ronde: `live_eval/report.rs::plugin_service` hanya memanggil `catalog(true)`. Detail plugin (skema field, output) diunduh di latar belakang dan `PluginService::refresh_catalog_for_builder` (yang dipanggil `commands/builder.rs` sebelum tiap build di aplikasi, dan folder `plugin-details/` disimpan antar sesi) tidak dipanggil harness, yang memakai folder data kosong tiap ronde. Di aplikasi, `plugin_prompt::for_builder` memuat per langkah `Fields (* required): path* (string), rows* (array) ... Outputs: data` (sampai 8 field, wajib dulu).

Akibatnya: (a) sebagian "model tidak tahu kontrak" di kajian (K1, 66% pesan mekanis) adalah artefak harness, dan besarnya tidak bisa diukur ulang tanpa model; (b) skema katalog juga baru tersedia di tengah build sehingga pemeriksa field plugin (`plugin_steps::config_problems`) tidak jalan di draf pertama dan pesan kompilasi mentah (`missing required config field rows`) yang terkirim. Perbaikan harness: `plugin_service` menunggu sinkron detail dan menerbitkan katalog (`wait_for_detail_sync`, `publish_known_catalog`). Ukuran kartu: untuk enam plugin x 8 langkah (32 langkah, 8 field, dari `plugin-details` rig) sekitar 6.300 karakter (~1.560 token) vs 1.420 karakter judul saja; aplikasi sudah membayar itu, jadi usulan "kartu kontrak" tidak menambah token di aplikasi.

## 2. Yang diubah (Rust, generik)

| Perubahan | Berkas | Kelas pesan yang ditutup |
| --- | --- | --- |
| Semua temuan statis dalam **satu** pesan (`validate_draft_waiving` mengumpulkan, tidak lagi `return Err` per tingkat; digabung `. Also: `). Dokumen yang hanya gagal kompilasi karena field langkah plugin dikompilasi sekali lagi dengan field itu diisi nilai bertipe benar (tidak pernah disimpan), jadi cek lain (penyedia model, persetujuan, tepian) ikut dalam pesan yang sama | `agent_builder/mod.rs`, `plugin_steps::with_required_fields_filled` | temuan serial K1 (tiga putaran untuk tiga tingkat) |
| Pesan skema memuat **kontrak langkah** (field wajib `*`, tipe, pilihan, output) dan **semua** masalah satu langkah sekaligus (sebelumnya hanya yang pertama) | `plugins/placeholder.rs` (`all_config_problems`, `catalog_contract`), `plugin_steps::config_problems` | `missing required config field rows` tiga kali di uc09 (model menebak `sheets`) |
| Field wajib yang ditulis dengan nama lain dari kelompok yang sama (`query` untuk `sql`, `endpoint` untuk `path`) dipindah aplikasi, hanya bila itu satu-satunya field wajib yang kurang, satu-satunya nama lain, dan bertipe sama (`plugin_field_aliases.yaml`, bukan kode per kasus) | `plugin_steps::mend_field_names` | uc09 putaran 1, uc10 `slack.api_request` `path` |
| Pagar kode tiga backtick di dalam teks dokumen (`.replace(/```json/gi, "")` di langkah `code`) tidak lagi dibaca sebagai pagar balasan: baris tidak dipotong dan pagar penutup harus berada paling menjorok tiga spasi | `extract.rs` | uc06: **empat putaran berturut-turut** di rerun4 dan di rerun6 (`unexpected character: ``` `), 8 dari 46 pesan |
| Cek data pribadi ditaruh sebelum model juga bila ada langkah di antara sumber dan model (`rule-check`, dsb.), pada tiap jalan masuk model yang datang dari sisi sumber | `block_checks::edges_after_source` | uc10 rerun6: temuan yang sama dikirim dua kali |

## 3. Cara mengukur (tanpa model) dan hasilnya

`live_eval/rca_replay.rs` (tes `#[ignore]`): balasan rekaman (`<ronde>/raw/<uc>/call-NN-reply.txt`: draf dan tiap putaran perbaikan) dimainkan berurutan sebagai jawaban model tiruan melalui `build_agent_in` (seluruh loop draf dan perbaikan aplikasi, berkas contoh asli, katalog plugin nyata). Yang dihitung: berapa panggilan model yang diminta loop sampai ada draf valid, dan pesan perbaikan yang dikirimnya. "Sebelum" = kode `main` (35108fb5, sudah berisi perbaikan N1 sampai N30), "sesudah" = cabang ini; keduanya dengan harness yang sama (detail plugin lengkap).

```
GRAPHRT_RCA_ROUND=~/.cache/graphrt-rounds/round-item378-rerun6 GRAPHRT_UC_DATA=~/.cache/graphrt-rounds/use-case-data \
GRAPHRT_RCA_OUT=out.json cargo test --lib agent_builder::live_eval::rca_replay -- --ignored --nocapture
```

**rerun4**

| Kasus | Balasan rekaman | Pesan perbaikan sebelum | sesudah | Temuan per pesan sebelum | sesudah |
| --- | ---: | ---: | ---: | --- | --- |
| uc02 | 1 | 0 | 0 | - | - |
| uc03 | 7 | 6 | 6 | 5,1,1,2,1,2 | 5,1,1,2,1,2 |
| uc04 | 5 | 4 | 4 | 1,1,2,1 | 5,2,2,1 |
| uc05 | 2 | 1 | 1 | 1 | 1 |
| uc06 | 6 | 4 | 0 | 1,1,1,1 | - |
| uc07 | 2 | 0 | 0 | - | - |
| uc08 | 1 | 0 | 0 | - | - |
| uc09 | 6 | 5 | 5 | 1,1,2,1,1 | 1,1,2,1,1 |
| uc10 | 7 | 6 | 5 | 3,1,1,1,1,1 | 3,1,1,1,1 |
| **jumlah** | | **26** | **21** | rata-rata 1.38, pesan >1 temuan: 6 | rata-rata 1.71, pesan >1 temuan: 8 |

**rerun6**

| Kasus | Balasan rekaman | Pesan perbaikan sebelum | sesudah | Temuan per pesan sebelum | sesudah |
| --- | ---: | ---: | ---: | --- | --- |
| uc02 | 1 | 0 | 0 | - | - |
| uc03 | 4 | 3 | 3 | 4,2,2 | 4,2,2 |
| uc04 | 3 | 1 | 1 | 5 | 6 |
| uc05 | 2 | 1 | 1 | 1 | 1 |
| uc06 | 5 | 4 | 0 | 1,1,1,1 | - |
| uc07 | 2 | 1 | 1 | 2 | 2 |
| uc08 | 1 | 0 | 0 | - | - |
| uc09 | 8 | 7 | 5 | 1,1,1,1,1,1,2 | 3,3,3,1,2 |
| uc10 | 4 | 3 | 1 | 2,1,1 | 2 |
| **jumlah** | | **20** | **12** | rata-rata 1.60, pesan >1 temuan: 7 | rata-rata 2.58, pesan >1 temuan: 10 |


Jumlah pesan perbaikan semua kasus yang bisa diputar: rerun4 **26 menjadi 21**, rerun6 **20 menjadi 12** (46 menjadi 33, minus 28%). rerun5 tidak bisa diputar (rekamannya tidak memuat balasan panggilan pertama). uc01 tidak ikut (memakai berkas dataset laporan, bukan `use-cases.json`).

Yang tidak terukur oleh replay: balasan rekaman adalah jawaban untuk pesan lama. Pesan yang memuat lebih banyak temuan sekaligus (rata-rata 1,38 menjadi 1,71 temuan per pesan di rerun4, 1,60 menjadi 2,58 di rerun6) diharapkan membuat model memperbaiki lebih banyak dalam satu putaran, tetapi itu hanya bisa dilihat di ronde berbayar; replay hanya menghitung putaran yang hilang karena aplikasi memperbaiki atau mengumpulkan sendiri. Skor `autoscore.py` tidak berubah oleh usulan ini (ia menilai agen akhir, dan agen akhir replay sama dengan rekaman kecuali perbaikan di atas); ia dipakai untuk usulan 3.

## 4. Tes

Tes unit baru: `rca1_tests` (draf salah di tiga tingkat kembali dengan ketiganya, masalah field dikatakan sekali), `plugin_steps::contract_tests` (kontrak di pesan, nama field dipindah, tidak dipindah bila dua kandidat, tipe lain, atau makna lain), `extract` (tiga backtick di teks dokumen, pagar menjorok), `block_checks` (cek sebelum model lewat langkah di antara, dan tidak bila ada jalan masuk lain). fmt, clippy `-D warnings`, `cargo test --lib`.

## 5. Perlu ronde berbayar untuk bukti akhir

- Apakah pesan dengan beberapa temuan benar-benar mengurangi putaran (jumlah draf tidak valid per kasus, uc03, uc04, uc09, uc10, uc06) dan tidak membuat model menulis ulang lebih banyak dari yang diminta.
- Efek kartu kontrak yang kini benar-benar ada di prompt ronde (rekaman lama tidak punya), pada kriteria a dan i.
- Perbaikan nama field (`query` menjadi `sql`, `endpoint` menjadi `path`) pada plugin lain: aplikasi hanya mencatatnya di log, tidak di balasan; kalau ronde menunjukkan nilai salah tempat, tambahkan kalimat untuk orang seperti pola `stuck_fixes`.
