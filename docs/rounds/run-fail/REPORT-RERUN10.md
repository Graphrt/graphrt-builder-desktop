# Ronde berbayar kesepuluh (rerun10): empat use case yang gagal di rerun9, setelah #537 sampai #540

Kode: main `64b582d9` (memuat #537 baris pengaturan wajib kosong, #538 cek menulis berkas, #539 server email tiruan, #540 halaman toko contoh). Tata cara seperti rerun9: mode hemat (`GRAPHRT_ADV_MODE=economy`), router `graphrt-auto` lewat proxy pencatat, harness `live_eval::advanced`, akun uji `router-e2e`, `GRAPHRT_MOCK_SERVICES=1` (server tiruan GitHub, Slack, **email** dan **halaman toko contoh**, token dan akun palsu). Urutan uc08, uc03, uc07, uc04, satu kali jalan per use case, tanpa pengulangan dan tanpa kegagalan alat. Data contoh ronde saja. Skrip dan statistik di `rerun10/`; rekaman mentah di `~/.cache/graphrt-rounds/round-item378-rerun10/`.

Dompet: grant Rp 60.000 (key `router-ukur-2026-12-14-rerun10-user`, dry-run dulu), saldo awal Rp 60.000, terpakai **Rp 31.810,2** (`not_revoked_micro` 31.810.170.354). Batas keras proxy Rp 57.000 total dan Rp 22.000 per kasus (terbesar uc03 Rp 15.398: tidak ada kasus terpotong, 0 panggilan ditolak proxy). Sisa grant dicabut sesudah ronde: `revoked_micro` 28.189.829.646, saldo `available_micro` **0** (dicek lewat `GET /v1/wallet`, juga `paid`, `trial` dan `held` 0).

## Angka utama

| | rerun9 (4 kasus ini) | **rerun10** |
| --- | ---: | ---: |
| Run tersimpan sukses | 0 dari 4 | **3 dari 4** (uc03, uc07, uc08); uc04 gagal |
| Agent sampai langkah kirim email, dan email diterima server tiruan | 0 | uc03 dan uc07 (uc08 tidak punya langkah kirim, lihat di bawah) |
| Langkah ambil halaman uc07 | `dns error` | 3 dari 3 toko 200 |
| Builder menandai belum siap | uc04 (satu alasan lain) | uc04 (`write_triage_sheet`) |
| Builder menanyakan atau menandai baris pengaturan kosong | tidak ada fitur | **tidak teruji**: tidak satu pun dari empat agent punya baris wajib kosong |
| Skor rubrik rata-rata (27 poin) | 18,0 (72) | **15,8 (63)** |
| Pesan perbaikan (draf tidak valid) | 27 | **36** |
| Biaya | Rp 31.370 | **Rp 31.810** |

Jujur: jalan sampai akhir membaik (0 dari 4 jadi 3 dari 4), tetapi dua dari tiga yang sukses punya syarat (uc08 tidak mengirim apa pun; uc07 diam-diam gagal pada 2 dari 5 produk), skor rubrik **turun**, pesan perbaikan **naik**, dan fitur yang diuji #537 tidak kena sama sekali.

## Gabungan 10 use case

Sukses run tersimpan: **9 dari 10** (rerun9: 6 dari 10). Enam use case sukses di rerun9 (uc01, uc02, uc05, uc06, uc09, uc10) **tidak dijalankan ulang**; angkanya diambil dari `REPORT-RERUN9.md` pada kode `0767eb0a`, bukan diukur ulang pada kode `64b582d9`. Empat sisanya diukur di sini. Dari sembilan itu yang jalan penuh tanpa syarat: tujuh (enam lama dan uc03); uc07 dan uc08 sukses dengan syarat di atas.

## Tabel 4 use case

| Use case | Run tersimpan | Langkah dan galat persis | Kelompok | Builder menandai atau menanyakan? | rerun9 |
| --- | --- | --- | --- | --- | --- |
| uc03 rekap harian | **sukses** (8 detik) | semua langkah sukses: `kirim_slack` (server tiruan), `kirim_email` `accepted: owner@rotimentari.example.test` | - | tidak perlu: baris `kirim_email_to` terisi dari jawaban kasus ("Email s..." di giliran 2) | gagal `kirim_email`: `No email password` |
| uc04 pilah email | **gagal** (1 detik) | `mask_email_body`: `` `text` must be of type string ``, lalu `triage_each_email`: `iteration item 2 failed`. `read_emails`/`list_inbox_emails` kini lewat (3 pesan dari server tiruan). Di cek: `write_triage_sheet`: `` `rows` must be all objects (one key per column) or all arrays `` | dokumen model (dua langkah berbeda) | **ya**, saat build: "Not ready to run: after the fixes the agent still stops when tried on your example files (step `write_triage_sheet` failed: `rows` must be all objects (one key per column) or all arrays). The agent is saved, but it needs fixing before it is used; it shows in your "Needs you" list." | gagal `read_emails`: `EMAIL_PASSWORD` |
| uc07 harga pesaing | **sukses dengan syarat** (11 detik) | tiga `fetch_*` 200 dari server tiruan; `compare_prices` gagal `` missing output `our_price` `` untuk produk 3 dan 4 (galat ditelan perulangan: `each_product` `errors` 2); `send_slack` dan `send_email` sukses, `accepted: owner@example.com` | dokumen model (2 dari 5 produk diam-diam gagal), alat ukur (alamat `owner@example.com` datang dari isian formulir persetujuan, bukan jawaban kasus `owner@gadgetgarasi.example.test`) | tidak | gagal `fetch_tokotekno`: `dns error` |
| uc08 notulen | **sukses dengan syarat** (29 detik) | `process_meeting_notes` (agent) menulis notulen dan Excel, `review_output` disetujui, `end`. **Tidak ada langkah kirim email sama sekali** | aplikasi (builder) | **tidak**. Giliran 4 builder menulis "menambahkan langkah peninjauan dan persetujuan (`human-input`) sebelum dikirimkan ke peserta melalui email", padahal dokumen akhir tidak punya langkah email. Tidak ada pertanyaan soal penerima | gagal `send_email_notes`: `` `to` is required `` |

## Apakah builder menandai atau menanyakan isian kosong? (#537)

**Tidak teruji di ronde ini, dan itu harus dibaca jujur.** Jawaban kasus mengisi penerima di uc03 (baris `kirim_email_to`) dan uc07 (alamat di formulir persetujuan, bukan tabel); uc04 tidak mengirim; uc08 membuang langkah kirim, jadi baris `recipient_emails` yang jadi penyebab rerun9 tidak pernah ada. Penanda belum siap yang muncul (uc04) berasal dari run error lama, bukan dari #537. Jalur #537 hanya terbukti oleh tes unit dan replay rekaman rerun9 (3 dari 9 agent tertandai, 0 salah tanda).

## Skor rubrik 27 poin

Satu penilai, **tidak buta** terhadap rerun9 dan perubahan yang diuji. a, b, d, e, f, i dari `autoscore.py`; c, g, h dari pembacaan transkrip, alur dan `events.jsonl`, singkat. Kasus lain tidak dinilai ulang.

| Kasus | a | b | c | d | e | f | g | h | i | **rerun10** | rerun9 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | ---: | ---: |
| uc03 | 3 | 1 | 3 | 1 | 3 | 3 | 2 | 2 | 2 | **20** | 20 |
| uc04 | 1 | 0 | 2 | 0 | 3 | 3 | 1 | 1 | 2 | **13** | 15 |
| uc07 | 3 | 2 | 2 | 0 | 2 | 3 | 1 | 1 | 1 | **15** | 19 |
| uc08 | 3 | 1 | 2 | 0 | 1 | 3 | 2 | 1 | 2 | **15** | 18 |
| **Jumlah** | | | | | | | | | | **63 (15,8)** | 72 (18,0) |

Selisih satu poin per kriteria wajar dari satu penilai; turunnya 9 poin dari empat kasus bukan bukti kemunduran produk (a naik di tiga kasus, sementara b, d dan i turun karena build uc03 dan uc04 memakai 19 dan 15 pesan perbaikan), tetapi juga tidak membuktikan perbaikan.

## Biaya, putaran dan hasil per use case

| Use case | Biaya (Rp) | rerun9 | Panggilan router | Pesan perbaikan | rerun9 | Build (detik) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| uc08 | 5.539 | 5.269 | 13 | 0 | 0 | 54 |
| uc03 | 15.398 | 12.425 | 31 | 19 | 11 | 254 |
| uc07 | 4.700 | 4.109 | 17 | 2 | 2 | 68 |
| uc04 | 6.171 | 9.567 | 32 | 15 | 14 | 142 |
| **Jumlah** | **31.810** | 31.370 | 93 | **36** | 27 | |

93 panggilan model: 90 jawaban 200 dan 3 jawaban 402 `confirm_required` (satu per uc03, uc07, uc04, panggilan Gemini besar); aplikasi mengonfirmasi dan mengulang, semuanya lalu 200. Rerun9 tidak punya satu pun. Bukan kegagalan alat dan bukan karena kehabisan saldo.

## Cacat baru (hanya dicatat, tidak diperbaiki)

1. **uc08**: builder mengaku menambahkan pengiriman email setelah persetujuan, dokumen akhir tidak punya langkah email (`agent`, `human-input`, `end` saja); cek menandai "Perbaikan terakhir membuat hasil lebih buruk, jadi saya kembali ke versi sebelumnya". Run "sukses" tidak membuktikan pengiriman. Ini juga yang membuat jalur #537 tidak teruji.
2. **uc07**: perulangan menelan galat per item (`missing output our_price` pada 2 dari 5 produk) dan run tetap "sukses" dengan laporan "3 dari 5". Alamat email datang dari isian formulir persetujuan (`owner@example.com`), bukan dari jawaban pengguna.
3. **uc04**: dua cacat dokumen berbeda: `write_triage_sheet` di cek (`rows` campuran) dan `mask_email_body` di run tersimpan (`text` bukan string pada pesan ke-2). Cek bilang 0 dari 13 butir terpenuhi karena run berhenti, sembilan butir "tidak bisa dicek".
4. **uc03**: 19 pesan perbaikan (rerun9: 11), 18 temuan percobaan; butir cek "3 produk terlaris" dan "persentase naik turun" di cek berisi "Tidak ada data"/0 padahal run tersimpan menulis produknya (cek memakai model murah).
5. Alat ukur: jawaban formulir persetujuan harness mengarang `owner@example.com` bila kasus tidak menyebut alamat.

## Batas bukti

Satu percobaan per kasus, satu penilai tidak buta; empat kasus menguji sebab rerun9 yang sudah dipindahkan (credential email, host contoh), jadi angka "3 dari 4 jalan" menunjukkan alat ukur dan langkah integrasi kini bekerja, bukan bahwa builder membuat agent yang benar. Penanda belum siap di Beranda tidak dibuka di aplikasi. Fitur #537 (baris kosong ditandai atau ditanyakan) butuh kasus yang tidak memberi penerima dan tetap punya langkah kirim; belum ada di ronde mana pun.
