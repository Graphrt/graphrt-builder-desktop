# Item 378: perbaikan cacat P1 dari ronde ulang rerun4 (N1 sampai N5)

Owner setuju: P1 dulu, tanpa ronde berbayar. Bukti di bawah dibuat **tanpa panggilan model**: tes unit (`src-tauri/src/agent_builder/rerun4_tests.rs`, dua tes di `brief_check/tests.rs`) dan replay mesin graphrt di data contoh (`live_eval/use_case_replay.rs`, kasus `rerun 4`). Flow akhir tiap kasus: `brief_check/fixtures/item378-rerun4-uc0X-flow.yaml`.

## Penyebab dan perbaikan (Rust, generik)

| # | Penyebab di rekaman | Perbaikan |
| --- | --- | --- |
| N1 uc03, uc10 | Cek "leave out" ada, tetapi langkah model membaca baris sheet mentah (`{{#baca_*.data.rows#}}`): perbaikan model menaruh pembacaan mentah kembali, dan cek itu tetap dianggap "menutupi" (`pii_checked` hanya melihat ada tidaknya `text-check`). Selain itu `detect: phone` graphrt hanya mengenal nomor berawalan `+`, sedangkan guard model juga berhenti pada `0812-5550-0111`, angka panjang (kartu, NIK) dan NPWP. | `block_checks::add_personal_data_checks`: cek leave-out tidak menutupi pembacaan baris asli; langkah model dialihkan ke `<cek>.fixed` dan menunggu cek (tepian sumber->model diganti). Aturan cek memuat bentuk yang sama dengan guard; cek buatan build lama diperbarui. `facts_without_pii_check` tidak lagi menerima cek leave-out untuk baris mentah. |
| N1 uc04 | Model di dalam perulangan membaca `item.from` dan isi surel dari plugin: "model input holds 1 email". | `add_item_personal_data_checks`: tiap kolom baris yang dibaca model di perulangan atas baris sheet dapat cek leave-out di dalam perulangan; langkah kirim tetap membaca alamat baris. Plugin pembaca pesan (`*.read_message` dsb.) diperlakukan seperti sumber sel. |
| N1 uc10 (supplier) | Alamat supplier ikut ke model, padahal hanya langkah kirim yang perlu. | Sama: model membaca `fixed`, `email.send_email` membaca sheet asli. |
| N2 uc07 | Bukan hasil build yang salah: uji coba menulis ulang persetujuan dan langkah pratinjau jadi `template-transform` **tanpa `parent`**, sehingga di dalam perulangan tepiannya melintasi scope. | `test_run/rewrite.rs` mempertahankan `parent`. |
| N3 uc07, uc10 | `move_to_table` berhenti bila dokumen sudah membaca `config/settings.csv` (ditulis model sendiri): file tidak dibuat (uc07) atau hanya 1 dari 3 baris (uc10). | `settings_table::completed`: satu baris untuk tiap `setting = '<kunci>'` yang dibaca dokumen, dengan bawaan dari `coalesce(...)`; baris orang tidak diubah. |
| N4 uc08 giliran 4, uc02 giliran 3 | Permintaan chat yang gagal dibangun tidak masuk brief maupun deskripsi, jadi cek tak pernah mendengarnya ("8 dari 8"). | `unbuilt.rs`: permintaan yang berakhir `DraftNotValid` disimpan (maks. 4); `check_agent` menambah satu butir wajib (dinilai) per permintaan, dihapus bila lulus atau berhasil dibangun kemudian. |
| N5 uc04 `uid` | Perulangan atas baris CSV contoh membaca `item.uid`, kolom yang tidak ada. | `item_fields::item_field_problem` di `validate_draft`. |
| N5 uc04 sheet | "Catat ke sheet triase" tanpa langkah tulis. | `sheet_write::missing_sheet_write` (waiver `sheet_write`). |

## Terbukti tanpa model

- Replay mesin graphrt: uc03 as built gagal `1 phone` -> mended **Succeeded**; uc10 as built gagal `3 email` -> mended **Succeeded**; uc07 uji coba jalan tanpa `crosses scopes` dan file pengaturan dibuat (`price_change_threshold,5.0`).
- Tes unit: N1 uc03/uc10/uc04 (struktur, idempoten, langkah kirim tetap membaca alamat), N2 (parent tetap, semua tepian satu scope, dua mode), N3 (uc07, uc10, uc03), N4 (uc08 giliran 4 dan uc02 giliran 3 jadi butir gagal; hilang bila lulus), N5 (uid, sheet).
- fmt, clippy `-D warnings`, `cargo test --lib` (3475 lulus).

## Perlu ronde berbayar

- Apakah builder, diberi pesan balik `item_fields` dan `sheet_write`, memperbaiki uc04 dalam batas putaran (replay hanya membuktikan pesan terkirim).
- Apakah giliran yang gagal (uc08 giliran 4, uc02 giliran 3) berhasil dibangun; kini hanya terbukti tidak hilang diam-diam.
- Ketepatan penilai murah untuk butir `unbuilt_N` pada agen sungguhan.
- Biaya, jumlah panggilan, skor rubrik; N6 sampai N12 tidak disentuh.

## Skor rubrik manual (catatan dan usulan, tidak dikerjakan)

Skor 27 poin ditulis manual; dua penilai bisa berbeda sampai 5 poin untuk satu agen. Usul: turunkan kriteria otomatis dari hasil cek yang sudah ada: a (valid dan jalan) dari butir `run` dan hasil uji coba; b (persyaratan) dari butir checklist lulus per jumlah butir; d (config terpisah) dari ada `config/*.csv` yang dibaca dan tidak ada angka/alamat literal di langkah; e (approval dan QC) dari ada `human-input` sebelum langkah kirim/tulis dan `rule-check`; f (jadwal) dari jadwal tersimpan versus permintaan; i (kegagalan builder) dari putaran dan panggilan di `proxy.jsonl`. Sisanya (g, h) dinilai satu penilai dengan daftar periksa tertutup ya/tidak berjawaban acuan, bukan skor bebas.
