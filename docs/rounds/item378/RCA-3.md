# Item 378: usulan 3 dari kajian akar masalah (RCA-3)

Usulan 3 dari `REPORT.md`: aplikasi sendiri (tanpa model) memindahkan nilai tetap ke file pengaturan dan memeriksa teks untuk pengguna. Dibuktikan lewat rekaman dulu (replay tanpa model, rerun4 dan rerun6), tanpa ronde berbayar, tanpa menyentuh wallet atau grant.

## 1. Temuan di rekaman

- **Alamat dan saluran tetap tertinggal ketika model menulis langkah pembaca `config/settings.csv` sendiri.** `settings_table::move_to_table` berhenti bila dokumen sudah membaca file itu (N3: agar tidak dobel). Di rerun6 keempat dokumen yang punya file sendiri (uc03, uc05, uc07, uc10) masih mengirim ke alamat email tertulis dan memposting ke saluran Slack tertulis (7 nilai: `to: owner@...`, `channel: "#penjualan-harian"`, ...). Nilai itu tidak ada di file yang orang ubah, jadi untuk mengubahnya orang harus minta lewat chat. Itu poin d yang hilang di kasus yang paling "sudah benar".
- **`autoscore.py` salah mencari file.** Ia mencari `config/*.csv` di dump `project-t*`, padahal harness menyimpannya di `workspace/agent-files/<id>/config/`. Empat agen yang punya file itu mendapat d = 1 bukan 2 (`rca3_d_score.py` memperbaiki lokasi dan memakai rumus yang sama).
- **Judul langkah buatan aplikasi tertinggal Inggris di agen Indonesia**: "Make sure every number of the text is in the facts", "Leave out emails and phone numbers before the AI reads the rows", "Hide personal data", "Read the settings", ... di tengah langkah berbahasa Indonesia (8 di rerun4, 7 di rerun6; uc02, uc03, uc10). `app_texts` hanya menerjemahkan beberapa teks.
- Bagian lain dari kajian ("teks untuk pengguna" kriteria g): dari 18 poin g yang hilang di rerun6, yang bisa dijaga kode hanya penanda bocor, bahasa teks tetap dan pemisah angka; yang terbesar adalah isi teks yang ditulis model, yang tidak bisa dijaga oleh struktur. Sebagian sudah ada (`number_format`, `leaked_text`, `reply_limits.yaml`). Pada PR ini hanya bagian teks buatan aplikasi sendiri yang diubah; g tidak diklaim naik.

## 2. Yang diubah (Rust, generik)

| Perubahan | Berkas |
| --- | --- |
| Alamat, saluran dan nomor telepon (`+62...`) yang tertulis di langkah plugin pindah ke baris tabel juga bila dokumen sudah membaca `config/settings.csv` sendiri. Langkah dan baris model tidak diubah; baris app dibaca langkah `app_settings` di belakang `start`. Teks langkah lain yang menyebut alamat atau saluran itu (persetujuan: "dikirim ke #gudang dan gudang@...") membaca barisnya juga (saluran hanya nama utuh). | `settings_table.rs` |
| Field yang berisi alamat dikenali juga dari skema katalog plugin (deskripsi field menyebut recipient, email address, channel, chat id), bukan hanya dari daftar nama; nama `phone`, `phone_number`, `whatsapp`, `channel_id` ditambah | `settings_table::field_holds_address` |
| Judul langkah yang ditambah aplikasi diterjemahkan untuk agen Indonesia dari tabel `app_titles.yaml` (judul model sendiri tidak disentuh) | `app_texts::localize_app_titles`, `app_titles.yaml`, dipanggil di loop draf |

## 3. Cara mengukur (tanpa model) dan hasilnya

`live_eval/rca_replay.rs::rca_literals` (tes `#[ignore]`): flow akhir tiap kasus (`<ronde>/raw/<uc>/graphrt-auto/<uc>-a1/flow.yaml`) dilewatkan pada langkah aplikasi yang sama dengan loop build, dan dihitung nilai tetap yang tersisa di langkah plugin dan judul Inggris buatan aplikasi di agen Indonesia.

```
GRAPHRT_RCA_ROUND=~/.cache/graphrt-rounds/round-item378-rerun6 GRAPHRT_RCA_OUT=<folder> \
cargo test --lib agent_builder::live_eval::rca_replay::rca_literals -- --ignored --nocapture
python3 docs/rounds/item378/rca3_d_score.py ~/.cache/graphrt-rounds/round-item378-rerun6 <folder> uc02 uc03 uc04 uc05 uc06 uc07 uc08 uc10
```

| | sebelum | sesudah |
| --- | ---: | ---: |
| rerun6: alamat/saluran tertulis di langkah plugin | 7 (uc03 2, uc05 2, uc07 1, uc10 2) | **0** |
| rerun4: alamat/saluran tertulis di langkah plugin | 1 (uc07) | **0** |
| rerun6: judul Inggris buatan aplikasi di agen Indonesia | 7 | **0** |
| rerun4: judul Inggris buatan aplikasi di agen Indonesia | 8 | **0** |

Kriteria d menurut rumus `autoscore.py` (file dicari di lokasi yang benar), delapan kasus rerun6 yang punya flow:

| uc02 | uc03 | uc04 | uc05 | uc06 | uc07 | uc08 | uc10 | jumlah |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 -> 1 | 2 -> 3 | 1 -> 1 | 2 -> 3 | 0 -> 0 | 2 -> 3 | 0 -> 0 | 2 -> 3 | **10 -> 14** (rata-rata 1,25 -> 1,75) |

Lima kasus yang tidak berubah (uc02, uc04, uc06, uc08, uc09) tidak punya alamat, saluran atau ambang yang tertulis di langkah: tidak ada yang bisa diangkat, dan d rendah di sana lebih mencerminkan rumus (butuh file `config/*.csv`) daripada cacat. Nilai lain yang tetap tertulis di langkah (angka di SQL, ambang di `rule-check`, jam di jadwal) tidak diangkat PR ini: tanpa skema yang menandainya, mengangkatnya salah-tebak (risiko di kajian) dan tidak terukur di rekaman.

## 4. Tes

`settings_table`: dokumen yang membaca file sendiri (uc03 rerun6) tetap mendapat baris alamat dan saluran, langkah dan baris model utuh, baris orang dipertahankan saat digabung, sekali cukup; nomor telepon di field tapi bukan di teks pesan; teks yang menyebut alamat dan saluran membaca barisnya (saluran `#gudang` tidak menyentuh `#gudang-lama`). `app_texts`: judul aplikasi diterjemahkan, judul model tidak, idempoten, bahasa lain tetap Inggris. fmt, clippy `-D warnings`, `cargo test --lib`.

## 5. Perlu ronde berbayar untuk bukti akhir

- Skor d dan g penilai manual pada agen yang dibangun ulang (replay hanya membuktikan nilai tertulis hilang dari flow, bukan penilaian orang).
- Apakah agen yang dibangun dengan `app_settings` berjalan di mesin (replay mengubah dokumen; uji jalan penuh dengan plugin terpasang belum dijalankan di ronde): `use_case_replay` pada flow baru bisa dijalankan gratis lebih dulu bila diizinkan.
- g (teks untuk pengguna) tetap perlu penilai: PR ini tidak mengklaim kenaikannya.
