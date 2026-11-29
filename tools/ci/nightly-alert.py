#!/usr/bin/env python3
"""Reconcile master Validation failures into one issue; retry verified runner acquisition loss once.

Scheduled and master push runs share the tracker; each event's latest result keeps
it open or lets it close. Only scheduled runs are ever retried: re-running a push
would join the master concurrency group and could displace a newer pending push.
Only trusted default-branch code runs in the observer. No artifacts or log contents
are executed. The workflow serializes issue writes; issue state journals retry
claims before the API call so an ambiguous response cannot cause a second retry.
"""
import json
import os
from pathlib import Path
import re
import subprocess

REPOSITORY = 'teng-lin/patina-iptv'
WORKFLOW = '.github/workflows/validation.yml'
MARKER = '<!-- patina-nightly-validation:v1 -->'
STATE = re.compile(r'<!-- patina-nightly-state:(.+?) -->')
TITLE = 'CI: master Validation failures'
EVENTS = {'schedule': 'scheduled', 'push': 'master push'}
# Master validation keeps only the newest pending push and cancels the one it
# replaces; such cancellations say nothing about master's health. A cancelled
# push whose real jobs already failed is still a failure (`failed_before_cancel`).
UNRECORDED_PUSH = ('cancelled', 'skipped')
FAILED = ('failure', 'timed_out')
HISTORY = 30
RUNNER_UNAVAILABLE = 'The job was not acquired by Runner of type hosted even after multiple attempts'
PROXIES = {'validation', 'android', 'test (ubuntu-24.04)', 'test (macos-15)'}


def api(path, method='GET', data=None, paginate=False):
    command = ['gh', 'api', '--method', method]
    if paginate:
        command += ['--paginate', '--slurp']
    command += [f'repos/{REPOSITORY}/{path}']
    if data is not None:
        command += ['--input', '-']
    result = subprocess.run(command, input=None if data is None else json.dumps(data),
                            text=True, capture_output=True, check=True, timeout=60)
    return json.loads(result.stdout) if result.stdout.strip() else None


def trusted(run):
    return (run.get('event') in EVENTS and run.get('head_branch') == 'master'
            and run.get('path', '').partition('@')[0] == WORKFLOW
            and run.get('head_repository', {}).get('full_name') == REPOSITORY)


def key(run):
    return f'{int(run["id"])}:{int(run["run_attempt"])}'


def order(record):
    return record['created_at'], record['id'], record['attempt']


def event_of(record):
    # Journals written before push runs were observed hold only schedules.
    return record.get('event', 'schedule')


def latest_by_event(state):
    latest = {}
    for record in sorted(state.values(), key=order):
        latest[event_of(record)] = record
    return latest


def classify(jobs, annotations):
    """Missing evidence, timeouts, product failures and deliberate cancels never retry."""
    primary = [job for job in jobs if job['name'] not in PROXIES]
    unsuccessful = [job for job in primary if job['conclusion'] not in ('success', 'skipped')]
    if not unsuccessful:
        return False
    for job in unsuccessful:
        # This observed GitHub platform annotation is positive evidence. A missing
        # log, a generic cancellation or an elapsed-time guess is insufficient.
        failures = [a['message'] for a in annotations.get(job['id'], [])
                    if a.get('annotation_level') == 'failure']
        if (job['conclusion'] != 'cancelled' or job.get('steps') != []
                or failures != [RUNNER_UNAVAILABLE]):
            return False
    # Exempt only the expected gate assertion, never checkout failures, gate
    # timeouts or missing step evidence on an otherwise recognized proxy name.
    for job in jobs:
        if job['name'] not in PROXIES or job['conclusion'] in ('success', 'skipped'):
            continue
        expected = ('Require every selected lane to pass' if job['name'] == 'validation'
                    else 'Run test \"$RESULT\" = success')
        steps = job.get('steps')
        if not isinstance(steps, list):
            return False
        failed_steps = [step['name'] for step in steps
                        if step.get('conclusion') not in ('success', 'skipped')]
        if job['conclusion'] != 'failure' or failed_steps != [expected]:
            return False
    return True


def failed_before_cancel(jobs):
    """Real (non-proxy) jobs of a cancelled push that had already failed."""
    return [job for job in jobs if job['conclusion'] in FAILED and job['name'] not in PROXIES]


def read_state(issue):
    if issue is None:
        return {}
    match = STATE.search(issue['body'] or '')
    if not match:
        raise ValueError('Tracking issue has no state journal; refusing to discard retry history')
    state = json.loads(match[1])
    if not isinstance(state, dict):
        raise ValueError('Invalid nightly state journal')
    return state


def body(state):
    records = sorted(state.values(), key=order, reverse=True)
    latest = latest_by_event(state)
    lines = [MARKER, 'Managed by the master Validation observer. Refs #337.', '',
             'The issue stays open while the latest scheduled or the latest master push Validation run '
             'is unsuccessful, and closes once the latest of each has succeeded.', '']
    for event, label in EVENTS.items():
        if record := latest.get(event):
            lines.append(f'Latest {label} run: [{record["id"]}](https://github.com/{REPOSITORY}/actions/runs/{record["id"]}) '
                         f'(attempt {record["attempt"]}): **{record["conclusion"]}**.')
    lines += ['', 'Schedule delay is measured from 03:17 UTC to run creation; it is separate from job failures.', '',
              '| Event | Run / attempt | Created (UTC) | Schedule delay | Result | Retry |',
              '|---|---|---|---|---|---|']
    for record in records[:20]:
        delay = '-' if record.get('delay_minutes') is None else f'{record["delay_minutes"]} min'
        lines.append(f'| {event_of(record)} | [{record["id"]}](https://github.com/{REPOSITORY}/actions/runs/{record["id"]}) / '
                     f'{record["attempt"]} | {record["created_at"]} | {delay} | '
                     f'{record["conclusion"]} | {record["retry"]} |')
    for event, label in EVENTS.items():
        if (record := latest.get(event)) and record['jobs']:
            lines += ['', f'Non-successful jobs in the latest {label} attempt:']
            lines += [f'- [{job["name"]}](https://github.com/{REPOSITORY}/actions/runs/{record["id"]}/job/{job["id"]}): '
                      f'{job["conclusion"]}' for job in record['jobs']]
    lines += ['', 'Retry requires a scheduled run, a cancelled job with no steps and the explicit GitHub '
              'runner-acquisition failure annotation. Product failures, timeouts, missing evidence and manual '
              'cancellations stay red. Master push runs are never retried automatically. A retry uses '
              're-run-failed-jobs, including dependent gates; no selected lane is removed.', '',
              '<!-- patina-nightly-state:' + json.dumps(state, separators=(',', ':')) + ' -->']
    return '\n'.join(lines) + '\n'


def save(issue, state, client):
    healthy = all(record['conclusion'] == 'success' for record in latest_by_event(state).values())
    data = {'title': TITLE, 'body': body(state), 'state': 'closed' if healthy else 'open'}
    if issue is None:
        # Do not create a failure tracker merely to report healthy history.
        if healthy:
            return None
        return client('issues', 'POST', {k: v for k, v in data.items() if k != 'state'})
    return client(f'issues/{int(issue["number"])}', 'PATCH', data)


def observe(client=api, environment=None):
    from datetime import datetime

    environment = os.environ if environment is None else environment
    if (environment.get('GITHUB_REPOSITORY') != REPOSITORY
            or environment.get('GITHUB_REF') != 'refs/heads/master'
            or environment.get('GITHUB_EVENT_NAME') != 'workflow_run'):
        raise ValueError('Master Validation observer requires a trusted master workflow_run event')
    event = json.loads(Path(environment['GITHUB_EVENT_PATH']).read_text())['workflow_run']
    if not trusted(event) or event.get('status') != 'completed':
        raise ValueError('Only completed scheduled or push master Validation runs may be observed')

    issues = [issue for page in client('issues?state=all&creator=github-actions%5Bbot%5D&per_page=100', paginate=True)
              for issue in page if MARKER in (issue.get('body') or '') and 'pull_request' not in issue]
    if len(issues) > 1:
        raise ValueError('Duplicate nightly trackers require manual reconciliation')
    issue = issues[0] if issues else None
    state = read_state(issue)
    # Reconcile recent runs of both events as well as the event: default concurrency
    # can replace a pending observer. This also makes out-of-order delivery harmless.
    runs = {}
    for kind in EVENTS:
        recent = client(f'actions/workflows/validation.yml/runs?event={kind}&branch=master&per_page=10')['workflow_runs']
        runs.update({int(run['id']): run for run in recent if trusted(run) and run['event'] == kind})
    current = client(f'actions/runs/{int(event["id"])}')
    if not trusted(current) or current['event'] != event['event']:
        raise ValueError('Run identity changed')
    runs[current['id']] = current
    # Only the newest scheduled run can be retried; a newer push never makes it older.
    newest = max((run for run in runs.values() if run['event'] == 'schedule'),
                 key=lambda run: (run['created_at'], run['id']), default=None)
    changed = False
    retry_run = None
    for run in sorted(runs.values(), key=lambda run: (run['created_at'], run['id'])):
        if run['status'] != 'completed' or key(run) in state:
            continue
        if run['event'] == 'push' and run['conclusion'] == 'skipped':
            continue
        pages = client(f'actions/runs/{int(run["id"])}/attempts/{int(run["run_attempt"])}/jobs?per_page=100',
                       paginate=True)
        jobs = [job for page in pages for job in page['jobs']]
        # A superseded push is cancelled while it runs, but jobs that finished
        # first still report real failures (7ab67afd's macOS host tests in run
        # 46277019005): record those, and only those, as a failed push.
        superseded = run['event'] == 'push' and run['conclusion'] in UNRECORDED_PUSH
        if superseded and not failed_before_cancel(jobs):
            continue
        if not jobs:
            raise ValueError('Missing jobs; refusing to infer a nightly result')
        candidate = (run['event'] == 'schedule' and run['id'] == newest['id'] and run['run_attempt'] == 1
                     and run['conclusion'] == 'failure')
        annotations = {}
        for job in jobs:
            if candidate and job['conclusion'] == 'cancelled' and job['name'] not in PROXIES:
                check_id = int(job['check_run_url'].rsplit('/', 1)[1])
                annotation_pages = client(f'check-runs/{check_id}/annotations?per_page=100', paginate=True)
                annotations[job['id']] = [a for page in annotation_pages for a in page]
        delay = None
        if run['event'] == 'schedule':
            created = datetime.fromisoformat(run['created_at'].replace('Z', '+00:00'))
            scheduled = created.replace(hour=3, minute=17, second=0)
            # Before today's cron slot a run belongs to the preceding day's schedule.
            if scheduled > created:
                from datetime import timedelta
                scheduled -= timedelta(days=1)
            delay = int((created - scheduled).total_seconds() // 60)
        record = {'id': run['id'], 'attempt': run['run_attempt'], 'event': run['event'],
                  'created_at': run['created_at'],
                  'conclusion': 'failure (cancelled after failed jobs)' if superseded else run['conclusion'],
                  'delay_minutes': delay,
                  'retry': 'not eligible' if run['event'] == 'schedule' else 'never (push)', 'jobs': [
                      {k: job[k] for k in ('id', 'name', 'conclusion')}
                      for job in jobs if job['conclusion'] not in ('success', 'skipped')]}
        eligible = candidate and classify(jobs, annotations)
        if eligible:
            record['retry'] = 'claimed once (API outcome may be unknown)'
            retry_run = run
        state[key(run)] = record
        changed = True
    if changed:
        # Reconcile the whole window before publishing its latest result. Saving
        # historical failures one by one could briefly reopen a healthy tracker
        # or leave it stale if a later API request fails.
        # Keep each event's own history: frequent pushes must not evict the
        # scheduled runs (and their retry claims) that are still reconciled.
        state = dict(sorted(((name, record) for name, record in state.items()
                             if sum(event_of(other) == event_of(record) and order(other) > order(record)
                                    for other in state.values()) < HISTORY),
                            key=lambda pair: order(pair[1])))
        issue = save(issue, state, client)
    if retry_run is not None:
        # The complete journal, including this claim, is durable before the POST.
        client(f'actions/runs/{int(retry_run["id"])}/rerun-failed-jobs', 'POST', {})
        state[key(retry_run)]['retry'] = 'requested once'
        save(issue, state, client)
    return state


if __name__ == '__main__':
    observe()
