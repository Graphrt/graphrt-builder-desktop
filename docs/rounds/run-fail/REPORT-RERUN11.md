# Ronde berbayar kesebelas (rerun11): uc07, uc08, uc10 setelah #543 dan #544

Kode: main `ceb36211` (memuat #543 klaim saluran kirim dan tombol persetujuan kirim dicocokkan dengan dokumen, dan #544 "Selesai sebagian"). Tata cara seperti rerun10: mode hemat (`GRAPHRT_ADV_MODE=economy`), router `graphrt-auto` lewat proxy pencatat, harness `live_eval::advanced`, akun uji `router-e2e`, `GRAPHRT_MOCK_SERVICES=1` (server tiruan GitHub, Slack, email, halaman toko contoh), **katalog plugin penuh** (177 plugin dari marketplace; ronde sebelumnya tidak memakainya). Urutan uc08, uc07, uc10, satu kali jalan per use case, tanpa pengulangan dan tanpa kegagalan alat. Data contoh ronde saja. Skrip dan statistik di `rerun11/`; rekaman mentah di `~/.cache/graphrt-rounds/round-item378-rerun11/`.

Dompet: grant Rp 45.000 (key `router-ukur-2026-12-14-rerun11-user`, dry-run dulu), saldo awal Rp 45.000, terpakai **Rp 19.486,8** (`not_revoked_micro` 19.486.801.759). Batas keras proxy Rp 43.000 total dan Rp 22.000 per kasus (terbesar uc07 Rp 7.575: tidak ada kasus terpotong, 0 panggilan ditolak proxy). Sisa grant dicabut sesudah ronde: `revoked_micro` 25.513.198.241, saldo `available_micro` **0** (dicek lewat `GET /v1/wallet`: `paid`, `trial`, `held` juga 0).

## Jawaban pertanyaan utama

**Tidak terbukti, karena pemeriksaannya tidak kena sama sekali.** Di tiga use case tidak ada satu pun kalimat balasan builder yang dibuang karena klaim kirim tanpa langkah (`No step of this agent sends through ...` tidak muncul), tidak ada tombol persetujuan yang ditandai "menjanjikan pengiriman" (`Not ready: the button ... promises a send` tidak muncul), dan tidak ada run tersimpan dengan item gagal (`handled_errors` 0 di uc07; uc08 bersih; uc10 gagal total, bukan sebagian). Jadi tidak ada pesan builder ke model atau ke pengguna dari #543 atau #544 untuk dikutip, tidak ada kiriman balik, dan **tambahan biaya dari kiriman balik #543/#544 = Rp 0** (pemeriksaannya program, tanpa panggilan model). Hasil ini bukan bukti bahwa fiturnya gagal: tesnya hanya berjalan pada kasus yang kebetulan memicunya, dan ronde ini tidak memicunya.

## Tabel 3 use case

| Use case | Pemeriksaan #543/#544 kena? | Yang dilakukan model | Run tersimpan | Langkah dan galat persis | Pesan di server tiruan | rerun10 |
| --- | --- | --- | --- | --- | --- | --- |
| uc08 notulen | Tidak. Giliran 4 builder menulis "menambahkan langkah peninjauan dan pengiriman via email ke peserta rapat" dan dokumen **memang** punya `kirim_email` (`email.send_email`) di belakang `tinjau_pengiriman` | Menambah langkah kirim sendiri di giliran 4 (bukan karena kiriman balik) | **sukses** (33 detik) | semua langkah sukses; `kirim_email` `accepted: owner@example.test` (alamat dari isian formulir persetujuan harness, bukan jawaban kasus) | email 1, Slack 0 | sukses dengan syarat, **tanpa** langkah email (klaim palsu) |
| uc07 harga pesaing | Tidak. Run tersimpan: `handled_errors` 0, tidak ada `node_failed`, jadi tidak ada "Selesai sebagian". Tanda "Not ready to run" dari cek bukan dari #543/#544: `count_results` `TypeError: cannot read property 'name' of null` saat uji cek | Tidak ada kiriman balik | **sukses** (14 detik) | `fetch_*` 200 dari toko contoh; `send_email_report` `accepted: owner@example.com`; `send_slack_report` `ok` | email 1, Slack 1 | sukses dengan syarat, 2 dari 5 produk gagal diam-diam |
| uc10 stok menipis | Tidak. Persetujuan `approve_notification` berjudul "Setujui dan Kirim" dan teksnya "akan dikirim ke Slack dan email"; dokumen **tidak punya langkah email**, hanya `send_slack_message`. Pemeriksaan #543 lolos karena ada satu langkah saluran (Slack) sesudah tombol | Tidak menambah email. Dua putaran cek "Daftar yang sama juga dikirim ke email" gagal, model tidak mengubah apa pun ("Perbaikan terakhir tidak mengubah butir yang gagal") | **gagal** (1 detik) | `check_stock`: `invalid_input: query low_stock_items: Binder Error: Referenced column "setting" not found in FROM clause` | 0 (run berhenti sebelum kirim) | sukses (rerun9; tidak diulang di rerun10) |

Uc10 menunjukkan batas #543: pemeriksaan tombol hanya melihat **ada atau tidaknya** langkah kirim sesudahnya, bukan **saluran yang dijanjikan teks** ("Slack dan email"). Hanya dicatat, tidak diperbaiki.

## Skor rubrik 27 poin

Satu penilai, **tidak buta** terhadap rerun10 dan perubahan yang diuji. a, b, d, e, f, i dari `autoscore.py`; c, g, h dari pembacaan transkrip, alur dan `events.jsonl`, singkat.

| Kasus | a | b | c | d | e | f | g | h | i | **rerun11** | sebelumnya |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | ---: | ---: |
| uc07 | 3 | 0 | 2 | 1 | 2 | 3 | 1 | 1 | 1 | **14** | 15 (rerun10) |
| uc08 | 3 | 0 | 2 | 0 | 1 | 3 | 2 | 2 | 1 | **14** | 15 (rerun10) |
| uc10 | 1 | 2 | 1 | 1 | 3 | 3 | 1 | 1 | 1 | **14** | 20 (rerun9) |
| **Jumlah** | | | | | | | | | | **42 (14,0)** | 50 (16,7) |

Kolom b = 0 di uc07 dan uc08 karena cek terhadap permintaan tidak bisa memeriksa hasil (uc07 berhenti di uji cek; uc08 melihat dokumen tanpa hasil), bukan karena hasil run salah. Selisih satu poin per kriteria wajar dari satu penilai; turunnya dari 16,7 ke 14,0 tidak membuktikan kemunduran dan tidak ada perbaikan.

## Biaya

| Use case | Biaya (Rp) | rerun10 | Panggilan router | Pesan perbaikan (draf tidak valid) | Build (detik) |
| --- | ---: | ---: | ---: | ---: | ---: |
| uc08 | 5.450 | 5.539 | 13 | 1 | 52 |
| uc07 | 7.575 | 4.700 | 18 (16 jawaban 200, 2 `confirm_required` 402) | 5 | 111 |
| uc10 | 6.461 | (rerun9 3.500) | 19 (18 jawaban 200, 1 `confirm_required`) | 11 | 119 |
| **Jumlah** | **19.486** | | 50 | 17 | |

Tiga jawaban 402 `confirm_required` (panggilan besar): aplikasi mengonfirmasi dan mengulang, semuanya lalu 200. Bukan kegagalan alat dan bukan kehabisan saldo. Tambahan biaya kiriman balik #543/#544: Rp 0 (tidak ada kiriman balik). Pesan perbaikan di atas adalah validasi dokumen biasa (alur terputus, kolom tidak dibaca, dan sebagainya), bukan dari fitur yang diuji.

## Cacat baru (hanya dicatat, tidak diperbaiki)

1. **uc10**: persetujuan "Setujui dan Kirim" berjanji "Slack dan email", dokumen hanya mengirim ke Slack; #543 tidak menangkapnya karena ada langkah Slack sesudah tombol. Cek terhadap permintaan menandai email belum terkirim (`✗ Daftar yang sama juga dikirim ke email`), model tidak menambahnya, dan build tetap tidak ditandai belum siap.
2. **uc10**: run tersimpan gagal di `low_stock_items` (kolom `setting` tidak ada pada berkas pengaturan/tabel yang dibaca), padahal uji cek (`run_cheap`) "Succeeded" dua kali. Builder tidak menandai belum siap.
3. **uc10**: peringatan palsu "jadwal tersimpan (`0 0 7 * * Mon-Sat`) tidak sama dengan yang Anda minta (setiap hari pukul 07:00)" di giliran 4 dan 5; pengguna meminta Senin sampai Sabtu di giliran 3.
4. **uc07**: tanda "Not ready to run" karena `count_results` `TypeError: cannot read property 'name' of null` pada uji cek (0 detik, 0 panggilan model), tetapi run tersimpan sukses. Perulangan memproses 3 produk (`products_checked` 3), bukan 5, tanpa galat atau catatan produk yang terlewat.
5. **uc08**: cek terhadap permintaan 0 dari 6 karena yang diperiksa hanya dokumen tanpa hasil; model membaca "contoh notulen" dan menemukan isinya sama dengan transkrip (alat ukur: berkas contoh salinan transkrip).
6. Alat ukur: alamat penerima email uc07 dan uc08 datang dari isian formulir persetujuan harness (`owner@example.com`, `owner@example.test`), bukan dari jawaban kasus.

## Batas bukti

Satu percobaan per kasus, satu penilai tidak buta, tiga kasus. #543 dan #544 tetap hanya terbukti oleh tes unit dan replay rekaman; ronde berbayar ini tidak menghasilkan satu pun kasus yang memicunya, jadi "model menambah langkah kirim atau mengoreksi klaim setelah dikirim balik" dan "run sebagian gagal ditandai" **belum teruji dengan model sungguhan**. Kasus yang memicu #543 harus punya balasan yang berjanji mengirim lewat saluran tanpa langkahnya (di rerun10 uc08 begitu, di sini model menambah langkah sendiri). Kasus yang memicu #544 butuh run yang selesai dengan sebagian item gagal (rerun10 uc07; di sini 0 galat). Katalog penuh dipakai dan berjalan (177 plugin disinkronkan, 0 gagal), tanpa pengaruh yang terlihat pada hasil.
