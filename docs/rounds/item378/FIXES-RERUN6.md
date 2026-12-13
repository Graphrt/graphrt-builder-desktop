# Item 378: perbaikan cacat P1 dari rerun 6 (N20 sampai N22, N24, N25)

Owner setuju: fase 1 tanpa ronde berbayar. Bukti dibuat **tanpa panggilan model**: tes unit dan replay dokumen rekaman rerun 6 (`brief_check/fixtures/item378-rerun6-uc0{2,3,8}-flow.yaml`, tes di `src-tauri/src/agent_builder/rerun6_tests.rs`). N23 dan N15 tidak dikerjakan (lihat bawah).

## Penyebab dan perbaikan (Rust, generik)

| # | Penyebab di rekaman | Perbaikan |
| --- | --- | --- |
| N20 uc09 | Delapan draf tidak valid, masing-masing dengan masalah berbeda (`sql`, `rows`, input `file`, sintaks `message`, "top products", grounding atas daftar entitas), dan **draf kedelapan hanya salah di satu hal**: langkah tulis Excel tanpa persetujuan. Model membalas pesan perbaikan dengan pertanyaan ("Would you like me to add an approval step?"), bukan dokumen, dan putaran habis. Persetujuan sebelum langkah yang mengirim atau mengubah adalah langkah yang selalu sama. | `approval_mend::add_missing_approvals`: langkah yang mengirim tanpa persetujuan di jalurnya diberi `human-input` buatan app (tombol setuju dan lewati, bahasa pekerjaan) dan hanya tombol setuju yang menuju ke langkah itu. Satu per satu dari yang paling awal, sehingga rantai tiga pengiriman mendapat satu pertanyaan (cek "bertanya lagi" tidak mengirimnya kembali). Pencarian di host yang belum dipercaya tidak disentuh (jalannya tetap usulan "Trust host"). Dipanggil di jalur build tiap draf, sebelum validasi: tidak ada putaran model untuk ini. |
| N21 uc02 | Chatbot memakai `pii-mask`; plugin tidak terpasang, jadi tiap giliran chat berhenti `MissingPlugins` dan diserahkan ke pemilik dengan jawaban kosong. Pemasangan otomatis hanya terjadi di uji coba (butuh berkas contoh) dan `pii-mask` tidak ada di daftar yang boleh dipasang app. | `pii-mask` masuk `installable` (`trial_run.yaml`) dan `installable_plugins` (`brief_check.yaml`). Build tanpa berkas contoh (chatbot) kini memasang plugin yang dipakai langkahnya dan ada di daftar itu (`dry_run::install_used_plugins`), dengan izin yang katalog nyatakan; gagal hanya dicatat dan `MissingPlugins` tetap muncul seperti biasa di chat dan Needs. |
| N22 uc03, uc08 | Langkah `email.send_email` membaca subjek dari kolom form persetujuan. graphrt tidak mengisi default kolom: layar yang mengirimnya. Harness ronde menjawab `values: {}`, jadi subjek kosong dan run gagal `subject is required`. | (1) `email_subject::add_missing_subjects`: langkah email tanpa subjek (atau kosong) diberi nama agen; subjek yang hanya membaca satu kolom persetujuan yang tidak punya default membuat default kolom itu nama agen. (2) Harness menjawab seperti layar: default tiap kolom (`live_eval::form_answer`). Subjek yang ditulis model tidak diganti. |
| N24 uc01, uc02 | `429 provider_rate_limited` tidak diulang; hanya koneksi putus yang diulang sekali. | `transient_errors::retry_for`: batas laju (bukan saldo habis), galat server 5xx diulang tiga kali dengan jeda 4, 10, 25 dtk (atau `retry-after` penyedia, maks 45 dtk); percobaan terakhir melepas model yang dipilih mode hemat untuk tahap itu dan membiarkan router memilih (`graphrt-auto`). Uang, konfirmasi, permintaan salah, konteks terlalu panjang, masuk akun tidak diulang. |
| N25 uc07 | `stream_truncated` mengakhiri build. Sebagian aliran sudah ditagih. | Diulang **sekali** saja (tagihan sebagian tidak dilipat tiga), langsung tanpa model tahap itu. |

## Tidak dikerjakan

- **N23** (uc07 tanpa langkah baca halaman): butuh cek baru yang membaca maksud permintaan; bukan kecil. Tetap terbuka.
- **N15**: belum terbukti di rerun 6; rerun 7 memeriksa lagi.
- N26 sampai N30 tidak disentuh.

## Terbukti tanpa model

- `approval_mend` (dua tes): langkah pengirim tanpa persetujuan dapat satu; rantai dua pengiriman mendapat satu persetujuan di awal; sesudahnya `find_unapproved_steps` kosong; idempoten. `rerun6_tests`: dokumen uc08 dengan persetujuannya dicabut dan langkah email diganti POST (katalog plugin tidak ada di tes unit) diperbaiki sepenuhnya.
- `email_subject` (tiga tes) dan `rerun6_tests`: dokumen uc03 dan uc08 punya default pada kolom subjek, subjek tanpa default dan tanpa subjek diisi nama agen.
- `rerun6_tests`: flow chatbot uc02 menyebut `pii-mask` sebagai plugin yang kurang, dan `pii-mask` ada di daftar pasang otomatis.
- `transient_errors` (empat tes): jadwal ulang, percobaan terakhir tanpa model tahap, saldo habis/konfirmasi tidak diulang, aliran terputus sekali.
- fmt, clippy `-D warnings`, `cargo test --lib`.

## Perlu ronde berbayar (fase 2, rerun 7)

- Apakah uc09 sampai agen jadi, dan apakah persetujuan buatan app terasa wajar (satu pertanyaan, teks umum).
- Apakah chatbot uc02 menjawab setelah `pii-mask` terpasang di rig.
- Apakah run tersimpan uc03 dan uc08 lewat langkah email.
- Seberapa sering 429 terjadi dan apakah ulang plus lepas model tahap menolong (jumlah panggilan dan biaya).
