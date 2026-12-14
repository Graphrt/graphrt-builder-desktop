# Sisa kegagalan rerun9: empat perbaikan tanpa ronde berbayar

Bahan: `REPORT-RERUN9.md` dan rekaman `~/.cache/graphrt-rounds/round-item378-rerun9/`. Semua angka di bawah dari tes unit, `live_eval` (`rca_harness`) dan menjalankan `flow.yaml` tersimpan dengan model tiruan. Tanpa model berbayar, tanpa router, tanpa top up.

| Butir | PR | Alat ukur |
| --- | --- | --- |
| 1. Baris pengaturan wajib yang kosong menandai agent belum siap | #537 | `rca_harness::rca_empty_settings` |
| 2. Peringatan palsu "no .xlsx file was written" | #538 | `rca_harness::rca_check_files` |
| 3. Server email tiruan (SMTP + IMAP) di belakang `GRAPHRT_MOCK_SERVICES` | #539 | `mock_services::the_email_plugin_...` (ujung ke ujung), `rca_harness::rca_email_steps` |
| 4. Halaman toko pesaing contoh (uc07) lewat server tiruan | PR ini | `mock_pages::the_example_shop_pages_...` |

## Angka sebelum dan sesudah

| Ukuran (rekaman rerun9) | Sebelum | Sesudah |
| --- | ---: | ---: |
| Agent tersimpan ditandai belum siap karena baris wajib kosong | 0 dari 9 | **3 dari 9** (uc03, uc07, uc08); 0 salah tanda pada 6 agent yang jalan |
| Dari 4 agent gagal rerun9, tertangkap sebelum disimpan karena sebab ini | 0 | **3** (uc03, uc07, uc08); uc04 tidak punya baris pengaturan, sudah ditandai lewat `count_results` |
| Klaim palsu ".xlsx tidak tertulis" (uc06, uc09) | 2 dari 2 | **0 dari 2**; berkas ditulis cek: 2 (uc06) dan 3 (uc09), sama dengan run tersimpan |
| uc04 melewati `read_emails` (credential email) | gagal `No email password` | lewat; berhenti satu langkah kemudian di `each_email` |
| uc03 langkah kirim email | gagal `No email password` | terbukti jalan di tes ujung ke ujung (plugin sungguhan, server tiruan menyimpan 1 pesan) |
| uc07 `fetch_*` ke host contoh | `dns error` | tiga halaman terambil oleh run sungguhan dari server tiruan |

Dari empat kegagalan sisa rerun9: uc08 dan uc03 (baris penerima) dan uc07 (baris penerima tidak ada di tabel) kini tertangkap sebelum disimpan; uc03 dan uc04 melewati langkah email; uc07 melewati langkah ambil halaman. Tidak satu pun terbukti jalan sampai akhir: itu butuh ronde berbayar.

## Temuan di jalan (dicatat, tidak diperbaiki per use case)
- Penyebab "tidak ada berkas" ternyata bukan folder atau jalur: langkah `excel-csv.write` dianggap "mengirim" lalu hanya ditampilkan sebagai pratinjau di cek. Satu pintu lagi: persetujuan yang memulai dua langkah hanya meneruskan satu (uc09). Keduanya diperbaiki generik di #538.
- uc04: `iterator read_emails.data must be an array, got object` (daftar ada di `data.messages`); cek kini juga bilang tidak ada .xlsx (agent menulis .csv, permintaan minta Excel). Keduanya cacat dokumen sungguhan.
- uc09: butir "workbook punya sheet Summary, Checks, Exceptions" masih gagal di cek karena nama sheet tidak ikut teks yang dibaca cek (bukan berkas yang hilang).
- uc07: dokumen membaca `rows.0.email_recipient` dari `settings.csv` padahal tabelnya `setting,value,note`; kini ditandai belum siap lewat butir 1.

## Alat ukur tanpa mengubah produk
- Email: server SMTP/IMAP kecil (`mock_email_server.mjs`, TLS dengan sertifikat sekali pakai dari `openssl`), akun karangan, plugin percaya sertifikat itu hanya untuk 127.0.0.1 lewat modul yang diimpor di salinan harness. Kode plugin katalog tidak diubah.
- Halaman: server tiruan yang sama menyajikan `kompetitor-<toko>.html`, salinan CSV run memakai alamatnya, dan hanya di build tes `engine::harness_loopback` mengizinkan run menjangkau komputer ini (ditiadakan oleh `cfg(test)` di build rilis; kebijakan egress produk tetap).
- Semua mati bawaan, hidup dengan `GRAPHRT_MOCK_SERVICES=1`.

## Hanya bisa dibuktikan ronde berbayar
- Apakah builder, setelah diberi tahu baris kosong, mengisinya atau bertanya; penanda belum siap di Beranda (tidak dibuka di aplikasi).
- Agent uc03, uc04, uc07, uc08 jalan sampai akhir dengan model sungguhan setelah langkah email dan ambil halaman lewat; cacat dokumen sesudahnya (`each_email`, `count_results`) baru kelihatan di situ.
- Pemakaian `uc_files` yang mengarahkan CSV run ke server halaman di dalam `live_eval_advanced` (diuji dengan run langsung, bukan lewat ronde penuh).
