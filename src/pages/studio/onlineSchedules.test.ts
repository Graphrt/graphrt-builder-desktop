import { describe, expect, it } from 'vitest'
import type { OnlineSchedule } from '@/api/deployTypes'
import type { FlowInput } from '@/api/types'
import { initialRunInputValues } from '@/pages/agent-run/runInputValues'
import { defaultScheduleDraft, maxOnlineSchedules, nameForSchedule, scheduleDraftProblem, scheduleFromDraft } from './onlineSchedules'

const texts = { pickATime: 'Pick a time', tooMany: 'Too many' }
const city: FlowInput = { name: 'city', label: 'City', required: true, defaultValue: 'Jakarta' }

function schedule(name: string): OnlineSchedule {
  return { name, cron: '0 0 9 * * *', timezone: 'Asia/Jakarta', inputs: {} }
}

describe('times an online agent runs by itself', () => {
  it('names a time after what was picked and keeps names apart', () => {
    expect(nameForSchedule(defaultScheduleDraft, [])).toBe('weekdays-0900')
    expect(nameForSchedule(defaultScheduleDraft, ['weekdays-0900'])).toBe('weekdays-0900-2')
    expect(nameForSchedule(defaultScheduleDraft, ['weekdays-0900', 'weekdays-0900-2'])).toBe('weekdays-0900-3')
    expect(nameForSchedule({ ...defaultScheduleDraft, frequency: 'daily', time: '18:30' }, [])).toBe('daily-1830')
  })

  it('builds the schedule with the cron the local Schedule screen builds, and the inputs of every run', () => {
    const values = initialRunInputValues([city], null)
    expect(scheduleFromDraft(defaultScheduleDraft, [city], values, [])).toEqual({ name: 'weekdays-0900', cron: '0 0 9 * * Mon-Fri', timezone: 'Asia/Jakarta', inputs: { city: 'Jakarta' } })
    const custom = { ...defaultScheduleDraft, frequency: 'custom' as const, customWeekdays: [1, 3], time: '07:15', timeZone: 'Asia/Makassar' }
    expect(scheduleFromDraft(custom, [], {}, [])).toEqual({ name: 'custom-0715', cron: '0 15 7 * * Mon,Wed', timezone: 'Asia/Makassar', inputs: {} })
  })

  it('says what is missing and builds nothing', () => {
    expect(scheduleDraftProblem({ ...defaultScheduleDraft, time: '' }, [], {}, [], texts)).toBe('Pick a time')
    expect(scheduleDraftProblem({ ...defaultScheduleDraft, frequency: 'custom', customWeekdays: [] }, [], {}, [], texts)).toBe('Pick a time')
    expect(scheduleFromDraft({ ...defaultScheduleDraft, time: '' }, [], {}, [])).toBeNull()
    const full = Array.from({ length: maxOnlineSchedules }, (_, index) => schedule(`s${index}`))
    expect(scheduleDraftProblem(defaultScheduleDraft, [], {}, full, texts)).toBe('Too many')
    expect(scheduleDraftProblem(defaultScheduleDraft, [], {}, [], texts)).toBeNull()
  })

  it('asks for an input the agent needs', () => {
    const values = initialRunInputValues([{ ...city, defaultValue: undefined }], null)
    expect(scheduleDraftProblem(defaultScheduleDraft, [{ ...city, defaultValue: undefined }], values, [], texts)).not.toBeNull()
    expect(scheduleFromDraft(defaultScheduleDraft, [{ ...city, defaultValue: undefined }], values, [])).toBeNull()
  })
})
