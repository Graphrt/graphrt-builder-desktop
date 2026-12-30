import { defineMessages } from '../types'

/** Strings of what a build spends on models (screen 03): the cost line and the question above the amount that asks. */
export const buildSpend = defineMessages(
  {
    spentOfLimit: (spent: string, limit: string) => `Build cost so far is about ${spent} of ${limit}`,
    askTitle: 'Spend more on this build?',
    askBody: (above: string, upto: string) =>
      `Checking the result against your request and fixing it would take this build past ${above}. Go on, up to ${upto} at most?`,
    goOn: 'Go on',
    stopHere: 'Stop here',
    answering: 'Sending your answer…',
  },
  {
    spentOfLimit: (spent, limit) => `Biaya pembuatan agent sejauh ini sekitar ${spent} dari ${limit}`,
    askTitle: 'Tambah biaya untuk pembuatan agent ini?',
    askBody: (above, upto) =>
      `Mengecek hasil terhadap permintaan kamu dan memperbaikinya akan membuat biaya pembuatan agent ini lebih dari ${above}. Lanjutkan, paling banyak ${upto}?`,
    goOn: 'Lanjutkan',
    stopHere: 'Berhenti di sini',
    answering: 'Mengirim jawaban kamu…',
  },
)
