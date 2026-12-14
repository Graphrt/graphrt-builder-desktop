# Kajian run-fail (item 378, rerun 8): tiga usulan produk dan perbaikan alat ukur

Sumber: kajian `builder-run-fail-rca` (bagian 5): 7 dari 10 agent hasil builder gagal jalan di rerun8, 4 nyata (uc02, uc04, uc07, uc10), 3 artefak alat ukur (uc03, uc05, uc08). Semua bukti di bawah dari rekaman `~/.cache/graphrt-rounds/round-item378-rerun4..8`, tes unit, dan engine dengan model tiruan: tanpa model berbayar, tanpa router, tanpa top up.

## PR per butir

| Butir | PR | Ukuran (alat) |
| --- | --- | --- |
| Usulan 1: penjaga data pribadi hanya untuk data pengguna | #529 | `live_eval/rca_owner.rs` |
| Usulan 3: berkas yang dibaca dokumen ada di agent tersimpan | #530 | `live_eval/rca_files.rs` |
| Usulan 2: uji coba, label "ran", cek terhadap permintaan, build belum siap | #531 | `live_eval/rca_trials.rs` |
| Alat ukur (harness live_eval) | #532 | `live_eval/rca_harness.rs` |

## Angka sebelum dan sesudah

| Ukuran | Sebelum | Sesudah |
| --- | --- | --- |
| Guard engine yang menolak data pemilik (rerun8) | 2 (uc02, uc10) | 0 |
| `text-check` atas tabel pengaturan pemilik (rerun8) | 2 | 0 |
| Agent tersimpan yang membaca `config/settings.csv` tanpa berkas di run (rerun4-8) | 3 | 0 (run menaruh teks yang disimpan) |
| Uji coba rerun8: menemukan masalah sebelum simpan | 0 dari 9 ("ran" 9) | 3 (uc04 `credit_card`, uc05, uc10) |
| Uji coba rerun6 / rerun7 | 0 / 1 | 2 / 2 |
| Kasus rekaman dengan nilai kasus sampai ke agent (rerun8) | 1 dari 4 | 2 dari 4 |
| Isian wajib formulir persetujuan yang dibiarkan kosong (rerun7, rerun8) | 1 / 1 | 0 / 0 |
| Klaim "berkas .xlsx tidak tertulis" yang dibantah folder run (rerun8) | dilaporkan apa adanya | ditandai `CHECK-VS-RUN` |

## Klaim kajian yang belum terbukti, kini dicek

- uc07, folder tidak dibuat: **terbukti** dari kode (`save_config` keluar tanpa catatan folder; run menyalin dari folder saja) dan tes `rates_file`; diperbaiki di #530.
- Isi tabel pengaturan saat uji coba uc10: **terisi** (galat menyebut `kirim_email_to: contains an email address`); yang salah adalah label "ran" (#531).

## Belum terbukti dan butuh ronde berbayar

- Berapa kegagalan yang hilang bergantung pada model memperbaiki temuan yang kini tertangkap; dengan model tiruan hanya "tertangkap sebelum disimpan" yang terukur.
- Chatbot dengan `pii-mask` dan pencarian pengetahuan sungguhan (uc02): hanya tes engine untuk pemeriksaan teks pelanggan dan penghitungan guard pada dokumen tersimpan.
- Penanda "belum siap" pada build sungguhan, dan tampilannya di Beranda (tidak dibuka di aplikasi).
- uc07 sampai selesai: sebab kedua ada di router (di bawah).
- Server tiruan GitHub dan Slack (#532): terbukti ujung ke ujung dengan plugin `github` dan `slack` sungguhan dari katalog (tes `--ignored`, `GRAPHRT_MOCK_SERVICES=1`); sebab sebelumnya: plugin yang di-link dari folder belum dipercaya, dan token hanya diberikan ke plugin tepercaya. Harness kini mempercayainya seperti klik pemilik; aturan produk tidak diubah. Mati secara bawaan.

## Perlu dikerjakan di repo lain

- **Graphrt/graphrt-router**, `src/provider/gemini.rs`, `gemini_schema`: ubah `type: [x, "null"]` menjadi `nullable: true` seperti `graphrt-llm/src/gemini.rs::to_gemini_schema` (graphrt v0.17.0). Tanpa ini uc07 gagal `Unknown name "type" at 'generation_config.response_schema...'` lewat router. Klon lokal (41d3afb) mungkin lebih lama dari yang terpasang.
- **graphrt (engine)**: opsi `pii_guard` yang memeriksa hanya pesan pengguna, bukan konteks pencarian, akan menggantikan pemeriksaan teks pengganti di #529 untuk chatbot yang memakai `memory`. Tidak dikerjakan.


Lanjutan rerun9 (empat perbaikan sisa kegagalan, tanpa ronde berbayar): [FOLLOWUP-RERUN9.md](FOLLOWUP-RERUN9.md).
