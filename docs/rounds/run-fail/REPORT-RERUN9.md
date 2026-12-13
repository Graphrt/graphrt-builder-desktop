# Ronde berbayar kesembilan (rerun9): sepuluh use case penuh setelah #529 sampai #532 dan skema Gemini di router

Kode: main `0767eb0a` (memuat #529, #530, #531, #532; #534 tidak terkait). Mode hemat (`GRAPHRT_ADV_MODE=economy`), router `graphrt-auto` lewat proxy pencatat, harness `live_eval::advanced`, akun uji `router-e2e`, `GRAPHRT_MOCK_SERVICES=1` (server tiruan GitHub dan Slack, token palsu). Urutan seperti rerun8: uc09, uc02, uc03, uc08, uc07, uc04, uc05, uc10, uc06, uc01. Satu kali jalan per use case, tidak ada pengulangan. Data contoh ronde, tidak ada data MAP mentah. Skrip, statistik proxy dan dokumen grant di `rerun9/`; rekaman mentah di `~/.cache/graphrt-rounds/round-item378-rerun9/`.

Dompet: grant Rp 150.000 (key `router-ukur-2026-12-14-rerun9-user`, dry-run dulu), saldo awal Rp 150.000, akhir **Rp 74.916,2** (terpakai **Rp 75.083,8**); batas keras per kasus Rp 28.000 dan total Rp 147.000 di proxy (tidak ada panggilan ditolak proxy). Sisa grant dicabut sesudah ronde: `revoked_micro` 74.916.177.531, saldo `available_micro` **0** (dicek lewat `GET /v1/wallet`).

## Angka utama

| | rerun8 | **rerun9** |
| --- | ---: | ---: |
| Run tersimpan sukses | 3 dari 10 | **6 dari 10** (uc01, uc02 12/12 jawaban, uc05, uc06, uc09, uc10) |
| Skor rubrik rata-rata (27 poin) | 16,3 (163) | **17,5 (175)** |
| Pesan perbaikan (draf tidak valid) | 84 | **69** |
| Biaya total | Rp 88.998 | **Rp 75.083** |
| Panggilan model ke router bukan 200 | 20 (Gemini, uc07) | **0 dari 196** |
| Uji coba: menemukan masalah / jalan sampai akhir | sedikit / 9 dari 9 "ran" (uc10, uc05 sebenarnya berhenti) | **17 menemukan masalah, 39 jalan** |
| Agent ditandai belum siap sebelum disimpan | tidak ada fitur | uc04 |

Empat kegagalan sisa bukan dari sebab ronde kedelapan: dua karena rig tanpa credential email (uc03, uc04), satu karena nama host pesaing tidak ada (uc07), satu karena baris pengaturan penerima kosong (uc08). Jujur: **tidak ada satu pun dari empat kegagalan itu terbukti sebagai cacat dokumen yang tidak tertangkap**, tetapi tidak ada yang terbukti agent-nya benar juga: langkah setelah yang gagal tidak pernah jalan.

## Tabel 10 use case

| Use case | Run tersimpan | Langkah dan galat persis | Kelompok | Ditandai belum siap? | rerun8 |
| --- | --- | --- | --- | --- | --- |
| uc01 deck CRM | **sukses** (6 detik) | - | - | tidak | sukses |
| uc02 chatbot PDF | **12 dari 12 jawaban terisi** | - | - | tidak (chatbot) | 10 dari 12 kosong |
| uc03 rekap harian | gagal | `kirim_email`: `auth_error: No email password: set EMAIL_PASSWORD (an app password; allow it in permissions.env) or pass access_token on the node` (semua langkah sebelumnya sukses) | alat ukur (tidak ada credential email tiruan) | tidak | gagal `model_quota` (batas biaya) |
| uc04 pilah email | gagal | `read_emails`: sama, `EMAIL_PASSWORD`. Di cek terhadap permintaan: langkah `count_results` gagal `TypeError: cannot read property 'Priority' of null` | alat ukur (saved run) dan dokumen model (`count_results`) | **ya**: "Not ready to run ... step `count_results` failed" | gagal `detect: credit_card` |
| uc05 issue GitHub | **sukses** | - (token palsu, server tiruan) | - | tidak | gagal `GITHUB_TOKEN` |
| uc06 faktur PDF | **sukses** | - | - | tidak | sukses |
| uc07 harga pesaing | gagal | `fetch_tokotekno`: `connection: error sending request: client error (Connect): dns error ... Name or service not known` | alat ukur (host pesaing contoh tidak ada) | tidak | gagal `config/settings.csv` tidak ada |
| uc08 notulen | gagal | `send_email_notes`: `invalid_input: \`to\` is required` (baris `recipient_emails` di tabel pengaturan kosong; permintaan tidak menyebut penerima) | aplikasi (baris wajib kosong tidak ditandai) / alat ukur (kasus tak memberi penerima) | tidak | gagal `field penerima is required` |
| uc09 SQL ke Excel | **sukses** | - | - | tidak | sukses |
| uc10 stok menipis | **sukses** | - | - | tidak | gagal `text_check` |

Hitungan: sukses 6 (rerun8: 3), gagal 4 (rerun8: 7). Dari 4 gagal: rig 3 (uc03, uc04, uc07), aplikasi atau kasus 1 (uc08); cacat dokumen yang terlihat hanya `count_results` di uc04 (ditandai).

## Empat kegagalan nyata rerun8

| Use case | Hilang? | Bukti |
| --- | --- | --- |
| uc02 | **hilang** | 12 dari 12 jawaban terisi (`chat.json`); `flow.yaml` memakai `pii-mask` dan `text-check` atas teks pelanggan, langkah jawaban tanpa `pii_guard` (#529). Cek 4 dari 5. |
| uc10 | **hilang** | run sukses ("8 barang di bawah batas"); tidak ada `text-check` atas tabel pengaturan, uji coba `ran` 7 kali dan tidak ada temuan `text_check` (#529, #531). |
| uc04 | **`credit_card` hilang**, agent belum jalan | `flow.yaml` kini `detect: [phone, card]`: uji coba menemukan "`detect` knows email, phone, nik, npwp, card ...; not: credit_card" (satu temuan, `mask_pii`) dan model memperbaikinya (#531). Run tersimpan berhenti lebih awal di `read_emails` karena `EMAIL_PASSWORD` (rig), dan cek menemukan cacat lain di `count_results`, yang ditandai belum siap. |
| uc07 | **sebab lama hilang**, agent belum jalan | `config/settings.csv` ada di workspace run (#530) dan 0 galat Gemini dari 11 panggilan (skema router); run kini berhenti di `fetch_tokotekno` karena DNS nama host contoh. |

## Peringatan palsu cek terhadap permintaan

- uc06 kemarin "0 dari 12: unknown tool provider `files`": **hilang** (runner punya alat berkas, #531). Cek kini 6 dari 11 dan butir "Agent berjalan dengan file contoh" lulus.
- ".xlsx tidak tertulis": **masih ada** di uc06 dan uc09 (`no .xlsx file was written (the run wrote no file)`), padahal folder run tersimpan berisi berkas (uc06: 2 berkas, uc09: 3). Harness kini menandainya `CHECK-VS-RUN`, tetapi itu tidak memperbaiki produk. Dicatat sebagai cacat, tidak diperbaiki.

## Skor rubrik 27 poin

Satu penilai, **tidak buta** terhadap ronde sebelumnya dan terhadap perubahan yang diuji. a, b, e, f, i dari `autoscore.py` (lokasi berkas pengaturan dibaca dari `workspace/agent-files/`, seperti `rca3_d_score.py`, untuk d); c, g, h dari pembacaan ringkas isi cek dan transkrip, kurang dalam dibanding ronde kedelapan. a untuk uc04 diturunkan ke 1 karena build menandainya belum siap; uc01 dinilai manual.

| Kasus | a | b | c | d | e | f | g | h | i | **rerun9** | rerun8 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | ---: | ---: |
| uc01 | 3 | 2 | 3 | 1 | 2 | 3 | 1 | 2 | 2 | **19** | 18 |
| uc02 | 3 | 2 | 3 | 1 | 3 | 3 | 2 | 2 | 3 | **22** | 19 |
| uc03 | 2 | 2 | 3 | 3 | 3 | 3 | 2 | 1 | 1 | **20** | 17 |
| uc04 | 1 | 1 | 2 | 1 | 3 | 3 | 1 | 1 | 2 | **15** | 14 |
| uc05 | 3 | 2 | 3 | 2 | 1 | 1 | 2 | 2 | 1 | **17** | 18 |
| uc06 | 3 | 1 | 2 | 0 | 1 | 1 | 1 | 2 | 1 | **12** | 14 |
| uc07 | 1 | 2 | 3 | 3 | 2 | 3 | 1 | 2 | 2 | **19** | 17 |
| uc08 | 1 | 2 | 2 | 3 | 1 | 3 | 1 | 2 | 3 | **18** | 13 |
| uc09 | 3 | 1 | 2 | 0 | 2 | 1 | 1 | 2 | 1 | **13** | 16 |
| uc10 | 3 | 2 | 3 | 3 | 1 | 3 | 2 | 2 | 1 | **20** | 17 |
| **Jumlah** | | | | | | | | | | **175 (17,5)** | 163 (16,3) |

Kenaikan terbesar dari kriteria a dan d; turun di uc05, uc06 dan uc09 (cek lebih keras, bukan perubahan agent). Selisih satu poin per kriteria wajar dari satu penilai; 12 poin total antar ronde belum membuktikan perbaikan kualitas teks (g, h tidak membaik).

## Biaya, putaran dan hasil per use case

| Use case | Biaya (Rp) | rerun8 | Panggilan router | Pesan perbaikan | rerun8 | Uji coba ran / menemukan masalah |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| uc09 | 8.613 | 8.040 | 17 | 6 | 7 | 8 / 1 |
| uc02 | 2.373 | 2.933 | 18 | 0 | 0 | tidak dicoba (chatbot) |
| uc03 | 12.425 | 21.792 | 31 | 11 | 17 | 6 / 3 |
| uc08 | 5.269 | 5.456 | 11 | 0 | 0 | tidak dicoba |
| uc07 | 4.109 | 8.317 | 11 | 2 | 13 | 5 / 0 |
| uc04 | 9.567 | 6.522 | 18 | 14 | 14 | 7 / 1 |
| uc05 | 4.976 | 5.266 | 13 | 4 | 8 | tidak dicoba |
| uc10 | 3.500 | 9.074 | 12 | 1 | 8 | 7 / 0 |
| uc06 | 2.816 | 2.632 | 33 | 0 | 1 | 5 / 0 |
| uc01 | 21.431 | 18.961 | 32 | 31 | 16 | 2 / 12 |
| **Jumlah** | **75.083** | 88.998 | 196 | **69** | 84 | 39 / 17 |

Batas per kasus Rp 28.000 tidak memotong kasus mana pun (terbesar uc01 Rp 21.431).

## Cacat baru (hanya dicatat, tidak diperbaiki)

1. **uc08**: baris pengaturan wajib kosong (`recipient_emails`) tidak ditandai oleh build; prompt persetujuan menulis "()" dan run gagal `to is required`. Cek terhadap permintaan lulus 7 dari 8 karena langkah kirim diganti pratinjau.
2. **".xlsx tidak tertulis" palsu** di uc06 dan uc09 masih ada (di atas).
3. **uc04**: `count_results` (langkah `code`) membaca `Priority` dari nilai null pada contoh; cacat dokumen sungguhan yang tertangkap dan ditandai, tetapi tidak diperbaiki setelah dua putaran.
4. **uc01**: 31 pesan perbaikan (rerun8: 16), delapan di antaranya aturan `missing_countries` yang sama; cek 12 dari 17 (rerun8: 14 dari 16), slide judul masih bulan lalu.
5. **Rig**: tidak ada credential email tiruan (uc03, uc04 gagal di langkah email) dan host pesaing contoh tidak ada (uc07). Perluasan server tiruan ke plugin email dan data host contoh akan menguji sisanya; dua gagal itu tidak membuktikan agent-nya salah atau benar.
6. uc03: giliran 2 berakhir sebagai pertanyaan builder (alamat penerima tidak ada di kasus); harness mencatatnya `TURN 2 FAILED`.

## Batas bukti

Satu percobaan per kasus, satu penilai tidak buta; sukses 6 dari 10 mengandung dua kasus (uc05, uc10) yang bergantung pada server tiruan yang memberi daftar tetap; tiga dari empat kegagalan menghentikan run sebelum langkah yang diuji perbaikan. Apakah penanda "belum siap" tampil benar di Beranda tidak diperiksa di aplikasi.
