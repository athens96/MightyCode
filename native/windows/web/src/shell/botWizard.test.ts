// MC-104: the bot wizard's 언제 and 얼마나 맡길까요 steps, drawn: the sentence on top, one card shape for every job with its
// conditions as chips, the raw rows under 고급, and what a trigger does with its two toggles in 얼마나 맡길까요.
import ko from '@locales/ko.json';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { BotWizardWordsBox, ConfirmStep, DraftSummaryCard, LimitsStep, PromptStep, TriggerActions, WhenStep } from './BotWizard';
import botWizardCss from './botWizard.css?raw';
import { choicesFor, choicesFromDraft, hasWizardJobs, newExtra, quickChoicesFor, supportsDryRun, type HostRule, type WizardChoices, type WizardModel, type WizardTemplate } from './botWizardRules';

const services = { t: translator([ko as Record<string, string>]) } as unknown as AppServices;
const draw = (element: ReturnType<typeof createElement>) => renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, element));
const release: HostRule = {
  where: [{ field: 'type', op: 'eq', value: 'mightywork.task.stage_changed' }, { field: 'task.to', op: 'eq', value: 'todo' },
    { field: 'task.title', op: 'matches', value: '^v?\\d+ 릴리스' }, { field: 'task.key', op: 'not_eq', value: 'MC-1' }],
  do: 'run', with: { command: '/release {{task.version}}' }, policy: { approve: true, oncePer: 'subject' },
};
const template: WizardTemplate = {
  id: 'mwRelease', icon: '🚀', category: 'c', label: 'MightyWork 릴리스 봇', what: '', instructions: 'i', needs: 'project', commandHint: '', prompt: 'p',
  jobs: [{ when: '릴리스 일감이 할 일로 가면', cron: null, rule: release, source: { kind: 'mcp', preset: 'mightywork' } }], examples: [], vars: [],
};
const model: WizardModel = { categories: [], templates: [template], workspaces: [], activeWorkspace: null, agents: [], bots: ['두부'], name: '콩이' };

describe('the 언제 step drawn (MC-104)', () => {
  const choices: WizardChoices = { ...choicesFor(model, template), project: 'MC', extra: [newExtra('github')] };

  it('reads the bot in a sentence and draws every job as the same card, conditions as chips, the rest under 고급', () => {
    const html = draw(createElement(WhenStep, { template, choices, bots: model.bots, onChange: () => {} }));
    expect(html).toContain('data-testid="bot-wizard-sentence"');
    expect(html).toContain('MightyWork MC 일감이 바뀌면 (할 일 단계로 바뀔 때, 제목 패턴 ^v?\\d+ 릴리스, task.key 같지 않음 MC-1) → 명령을 실행합니다: /release {{task.version}} (먼저 내 승인을 받음)');
    expect(html).toContain(' · 새 PR이 열리면 → 요청을 보냅니다');
    expect(html.match(/class="bot-wizard-job-card"/g)).toHaveLength(2);
    expect(html.match(/data-testid="bot-wizard-job-remove"/g)).toHaveLength(2);
    expect(html).toContain('data-testid="bot-wizard-cond-stage"');
    expect(html).toContain('data-testid="bot-wizard-cond-title"');
    // The task.key row is not a preset: a raw row under 고급, its op in words; 고급 opens since it has one.
    expect(html.match(/data-testid="bot-wizard-raw-row"/g)).toHaveLength(1);
    expect(html).toContain('<option value="not_eq" selected="">같지 않음</option>');
    expect(html).toMatch(/<details class="bot-wizard-advanced" open="">/);
    // A pull request's card offers its presets; the 추가 row shows 예약 and GitHub, the rest under 더 보기.
    expect(html).toContain('data-testid="bot-wizard-cond-add"');
    expect(html).toContain('data-testid="bot-wizard-add-schedule"');
    expect(html).toContain('data-testid="bot-wizard-add-more"');
    expect(html).not.toContain('data-testid="bot-wizard-add-mightywork"');
    // Nothing of what it does here.
    expect(html).not.toContain('bot-wizard-rule-do');
  });

  it('puts a template job taken away back from the 추가 row', () => {
    const html = draw(createElement(WhenStep, { template, choices: { ...choices, jobs: [false] }, bots: [], onChange: () => {} }));
    expect(html.match(/class="bot-wizard-job-card"/g)).toHaveLength(1);
    expect(html).toContain('data-testid="bot-wizard-restore"');
  });

  it('sets what each trigger does in 얼마나 맡길까요, by its words when there are several, with two plain toggles', () => {
    const html = draw(createElement(TriggerActions, { template, choices, onChange: () => {} }));
    expect(html).toContain('트리거가 할 일');
    expect(html.match(/data-testid="bot-wizard-limit"/g)).toHaveLength(2);
    expect(html).toContain('<option value="run" selected="">명령 실행하기</option>');
    expect(html).toContain('value="/release {{task.version}}"');
    expect(html).toContain('실행 전에 내 승인 받기');
    expect(html).toContain('기본으로 되돌리기 (켜짐)');
    expect(html).toContain('기본: 꺼짐');
    expect(html).toContain('같은 일감·PR엔 한 번만');
    const one = draw(createElement(TriggerActions, { template, choices: { ...choices, extra: [] }, onChange: () => {} }));
    expect(one).not.toContain('data-testid="bot-wizard-limit"');
    expect(one.match(/data-testid="bot-wizard-action"/g)).toHaveLength(1);
  });

  it('keeps every card border uniform, never a colored left edge', () => {
    expect(botWizardCss).not.toMatch(/\bborder-left\b|\bborder-inline-start\b/);
    expect(botWizardCss).not.toMatch(/box-shadow\s*:[^;]*\binset\s+[1-9]/);
  });
});

describe('easy permission presets, quick create and one-sentence draft summary (MC-176, MC-177)', () => {
  const everyday: WizardTemplate = {
    id: 'meetingNotes', icon: '📝', category: 'bot.wizard.category.docs', label: '회의록·메모 정리', what: '결정 사항과 할 일 정리',
    instructions: '회의록 정리', needs: 'nothing', commandHint: '', prompt: '', jobs: [], examples: [], vars: [], defaultPreset: 'readOnly',
  };
  const blank: WizardTemplate = {
    id: 'blank', icon: '✳️', category: 'bot.wizard.category.other', label: '빈 봇', what: '', instructions: '', needs: 'nothing',
    commandHint: '', prompt: '', jobs: [], examples: [], vars: [], defaultPreset: 'readOnly',
  };
  const richModel: WizardModel = {
    categories: [{ id: 'bot.wizard.category.docs', label: '문서·정리' }],
    templates: [everyday, template, blank],
    workspaces: [{ id: 'w1', name: 'Notes' }],
    activeWorkspace: 'w1',
    agents: [{
      id: 'claude', label: 'Claude Code', available: true,
      permissions: [
        { value: 'plan', label: '계획 모드' },
        { value: 'manual', label: '항상 묻기' },
        { value: 'acceptEdits', label: '파일 수정 허용' },
        { value: 'auto', label: '자동 모드' },
        { value: 'fullAccess', label: '권한 우회' },
      ],
      models: [],
    }],
    bots: [],
    name: '콩이',
  };

  it('draws 3 easy permission presets with detailed CLI modes behind an 고급 toggle', () => {
    const c = { ...choicesFor(richModel, everyday), permission: 'plan' };
    const html = draw(createElement(LimitsStep, {
      template: everyday,
      choices: c,
      agent: richModel.agents[0],
      budgetLabel: () => '$3',
      onPatch: () => {},
      onChange: () => {},
    }));
    expect(html).toContain('data-testid="bot-permission-preset-readOnly"');
    expect(html).toContain('data-testid="bot-permission-preset-folderOnly"');
    expect(html).toContain('data-testid="bot-permission-preset-freeConfirm"');
    expect(html).toContain('읽기·제안만');
    expect(html).toContain('지정 폴더만 정리');
    expect(html).toContain('자유 실행 (외부 전송·위험 작업은 확인)');
    expect(html).toContain('data-testid="bot-wizard-permission-advanced"');
    expect(html).not.toMatch(/data-testid="bot-wizard-permission-advanced"[^>]*open=""/);

    const custom = draw(createElement(LimitsStep, {
      template: everyday,
      choices: { ...c, permission: 'fullAccess' },
      agent: richModel.agents[0],
      budgetLabel: () => '$3',
      onPatch: () => {},
      onChange: () => {},
    }));
    expect(custom).toMatch(/data-testid="bot-wizard-permission-advanced"[^>]*open=""/);
  });

  it('draws one readable draft summary card with plain-language schedules, warnings, 바로 만들기 and 마법사에서 세부 조정', () => {
    const html = draw(createElement(DraftSummaryCard, {
      preview: {
        spec: {
          name: '아침메모',
          agent: 'claude',
          instructions: '매일 메모 폴더를 보고 오늘 할 일을 정리한다.',
          schedules: [{ cron: '0 8 * * 1-5', prompt: '오늘 할 일 정리' }],
        },
        warnings: ['⚠️ 주의할 점 테스트'],
        permissionPreset: '읽기·제안만',
      },
      fallbackName: '콩이',
      busy: false,
      onCreateNow: () => {},
      onCustomize: () => {},
      onDismiss: () => {},
    }));
    expect(html).toContain('data-testid="bot-draft-summary"');
    expect(html).toContain('@아침메모');
    expect(html).toContain('평일 오전 8:00');
    expect(html).not.toContain('0 8 * * 1-5');
    expect(html).toContain('읽기·제안만');
    expect(html).toContain('data-testid="bot-draft-warnings"');
    expect(html).toContain('data-testid="bot-draft-create-now"');
    expect(html).toContain('data-testid="bot-draft-customize"');
  });

  it('quick-creates everyday templates straight to confirm with standalone + safe preset defaults, and pre-fills drafts into the wizard', () => {
    const quick = quickChoicesFor(richModel, everyday);
    expect(quick.targetStep).toBe('confirm');
    expect(quick.choices.where).toBe(':independent');
    expect(quick.choices.permission).toBe('plan');
    expect(quick.choices.startOn).toBe(false);

    const needsProject = quickChoicesFor(richModel, template);
    expect(needsProject.targetStep).toBe('where');

    const prefilled = choicesFromDraft(richModel, {
      name: '정리봇',
      agent: 'claude',
      instructions: '메모를 정리한다.',
      budgetPerDay: 5,
      schedules: [{ cron: '0 8 * * 1-5', prompt: '할 일 요약' }],
    });
    expect(prefilled.name).toBe('정리봇');
    expect(prefilled.instructions).toBe('메모를 정리한다.');
    expect(prefilled.prompt).toBe('할 일 요약');
    expect(prefilled.budget).toBe(5);
    expect(prefilled.extra).toHaveLength(1);
    expect(prefilled.extra[0]?.kind).toBe('schedule');
  });
});

describe('voice input mics in BotWizard (MC-292)', () => {
  const drawWithVoice = (voiceEnabled: boolean, element: ReturnType<typeof createElement>) => {
    const store = {
      getState: () => ({ snapshot: { voiceEnabled } }),
      subscribe: () => () => {},
    };
    const svc = { t: translator([ko as Record<string, string>]), store } as unknown as AppServices;
    return renderToStaticMarkup(createElement(ServicesContext.Provider, { value: svc }, element));
  };

  it('shows VoiceFieldMic on step 1 one-sentence input when voice is on and hides it when off', () => {
    const props = {
      words: '',
      drafting: false,
      committingDraft: false,
      draftPreview: null,
      fallbackName: '콩이',
      onWordsChange: () => {},
      onImportRecipe: () => {},
      onDraft: () => {},
      onCreateNow: () => {},
      onCustomize: () => {},
      onDismissDraft: () => {},
    };
    expect(drawWithVoice(true, createElement(BotWizardWordsBox, props))).toContain('data-testid="bot-wizard-words-mic"');
    expect(drawWithVoice(false, createElement(BotWizardWordsBox, props))).not.toContain('data-testid="bot-wizard-words-mic"');
  });

  it('shows VoiceFieldMic on instructions and prompt textareas when voice is on and hides both when off', () => {
    const c = choicesFor(model, template);
    const onHtml = drawWithVoice(true, createElement(PromptStep, { template, choices: c, onChange: () => {} }));
    expect(onHtml).toContain('data-testid="bot-wizard-instructions-mic"');
    expect(onHtml).toContain('data-testid="bot-wizard-prompt-mic"');

    const offHtml = drawWithVoice(false, createElement(PromptStep, { template, choices: c, onChange: () => {} }));
    expect(offHtml).not.toContain('data-testid="bot-wizard-instructions-mic"');
    expect(offHtml).not.toContain('data-testid="bot-wizard-prompt-mic"');
  });
});

describe('bot wizard confirm step Dry Run (MC-179)', () => {
  it('draws Dry Run button, preview result card, and one-click execute & enable-schedule actions', () => {
    const c = choicesFor(model, template);
    const html = draw(createElement(ConfirmStep, {
      model,
      template,
      choices: c,
      agent: { id: 'claude', label: 'Claude Code', available: true, permissions: [], models: [] },
      whereLabel: () => '독립 봇',
      permissionLabel: () => '읽기·제안만',
      budgetLabel: () => '하루 $3',
      busy: false,
      dryRunning: false,
      dryRun: {
        ok: true,
        summary: '문서 폴더를 읽고 정리 계획을 세웠습니다.',
        plan: ['README.md 확인', 'SUMMARY.md 생성'],
        expectedChanges: [{ action: 'create', path: 'SUMMARY.md', detail: '요약 문서 생성' }],
        writeBlocked: false,
      },
      onPatch: () => {},
      onDryRun: () => {},
      onExecute: () => {},
      onCreateAndEnable: () => {},
      onDismissDryRun: () => {},
    }));
    expect(html).toContain('data-testid="bot-wizard-dry-run"');
    expect(html).toContain('미리보기 실행');
    expect(html).toContain('data-testid="bot-wizard-dry-run-result"');
    expect(html).toContain('SUMMARY.md');
    expect(html).toContain('data-testid="bot-wizard-dry-run-execute"');
    expect(html).toContain('이대로 실제 실행');
    expect(html).toContain('data-testid="bot-wizard-dry-run-enable"');
    expect(html).toContain('일정 켜고 만들기');
    expect(hasWizardJobs(template, c)).toBe(true);
    expect(supportsDryRun('claude')).toBe(true);
    expect(supportsDryRun('opencode')).toBe(false);
  });

  it('disables Dry Run button for agents without read-only CLI mode and hides schedule button when there are no jobs', () => {
    const emptyTemplate: WizardTemplate = { ...template, jobs: [] };
    const c = { ...choicesFor(model, emptyTemplate), agent: 'opencode' };
    const html = draw(createElement(ConfirmStep, {
      model,
      template: emptyTemplate,
      choices: c,
      agent: { id: 'opencode', label: 'opencode', available: true, permissions: [], models: [] },
      whereLabel: () => '독립 봇',
      permissionLabel: () => '읽기·제안만',
      budgetLabel: () => '하루 $3',
      busy: false,
      dryRunning: false,
      dryRun: {
        ok: true,
        summary: '계획만 확인',
        plan: ['파일 읽기'],
        expectedChanges: [],
        writeBlocked: true,
        blockedPaths: ['secret.txt'],
      },
      onPatch: () => {},
      onDryRun: () => {},
      onExecute: () => {},
      onCreateAndEnable: () => {},
      onDismissDryRun: () => {},
    }));
    expect(html).toMatch(/data-testid="bot-wizard-dry-run"[^>]*disabled=""|disabled=""[^>]*data-testid="bot-wizard-dry-run"/);
    expect(html).toContain('data-testid="bot-wizard-dry-run-write-blocked"');
    expect(html).toContain('data-testid="bot-wizard-dry-run-execute"');
    expect(html).not.toContain('data-testid="bot-wizard-dry-run-enable"');
  });
});

describe('local folder and web/RSS triggers in WhenStep (MC-178)', () => {
  it('offers folder and web add chips and renders their editors in WhenStep', () => {
    const folderJob = newExtra('folder');
    const webJob = newExtra('web');
    if (folderJob.kind !== 'folder' || webJob.kind !== 'web') throw new Error('unexpected kind');
    const c: WizardChoices = {
      ...choicesFor(model, template),
      jobs: [false],
      extra: [
        { ...folderJob, path: 'receipts', patterns: '*.pdf, *.png' },
        { ...webJob, url: 'https://example.com/feed.xml', mode: 'feed', everyMinutes: 30 },
      ],
    };
    const html = draw(createElement(WhenStep, { template, choices: c, bots: model.bots, onChange: () => {} }));
    expect(html).toContain('data-testid="bot-wizard-add-folder"');
    expect(html).toContain('data-testid="bot-wizard-add-web"');
    expect(html).toContain('data-testid="bot-wizard-extra-folder"');
    expect(html).toContain('data-testid="bot-wizard-extra-web"');
    expect(html).toContain('receipts 폴더에 파일이 들어오면');
    expect(html).toContain('https://example.com/feed.xml에 변화가 생기면');
  });
});

describe('a drafted schedule the wizard cannot edit, in the 언제 step (MC-177)', () => {
  it('shows the drafted schedule in words and as it is, with neither time kind picked and no days', () => {
    const drafted = choicesFromDraft(model, { name: 'b', schedules: [{ cron: '0 */2 * * *', prompt: 'go' }] });
    const html = draw(createElement(WhenStep, { template, choices: { ...drafted, jobs: [false] }, bots: [], onChange: () => {} }));
    expect(html).toContain('data-testid="bot-wizard-time-cron"');
    expect(html).toContain('2시간마다');
    expect(html).toContain('<code>0 */2 * * *</code>');
    expect(html).not.toContain('aria-checked="true"');
    expect(html).not.toContain('class="bot-wizard-days"');
  });
});
