"""The demo's sample tasks, without a server."""

from datetime import date

import pytest

from davboard import samples


@pytest.mark.unit
def test_due_dates_follow_the_given_day() -> None:
    early = dict(samples.calendars(date(2027, 1, 30)))
    late = dict(samples.calendars(date(2027, 2, 1)))

    # "TERMIN Thomsen Fällung Fichte" is due on the day itself, the one before
    # it a day earlier: across a month boundary the dates must still be dates.
    assert "DUE;VALUE=DATE:20270130" in early["davboard-demo-05.ics"]
    assert "DUE;VALUE=DATE:20270129" in early["davboard-demo-03.ics"]
    assert "DUE;VALUE=DATE:20270201" in late["davboard-demo-05.ics"]
    assert "DUE;VALUE=DATE:20270131" in late["davboard-demo-03.ics"]


@pytest.mark.unit
def test_every_sample_is_one_task_with_its_own_uid() -> None:
    calendars = samples.calendars(date(2027, 1, 30))

    uids = [line for _, text in calendars for line in text.split("\r\n") if line.startswith("UID:")]
    assert len(uids) == len(calendars) == len(set(uids)) == len(samples.TASKS)
    for _, text in calendars:
        assert text.count("BEGIN:VTODO") == 1
        assert text.endswith("END:VCALENDAR\r\n")


@pytest.mark.unit
def test_text_values_are_escaped() -> None:
    assert samples.escape("Ruft zurück, Rückschnitt; am Haus\nMorgen") == (
        r"Ruft zurück\, Rückschnitt\; am Haus\nMorgen"
    )
    assert samples.escape("a\\b") == r"a\\b"


@pytest.mark.unit
def test_the_repeating_samples_are_a_series_and_a_series_with_a_changed_date() -> None:
    weekly, moved = (text for _, text in samples.repeating(date(2027, 1, 30)))

    assert weekly.count("BEGIN:VTODO") == 1
    assert "RRULE:FREQ=WEEKLY" in weekly
    # The changed date is a VTODO of its own, in front of the series, a week
    # after the series starts and due a day later than the series would be.
    assert moved.count("BEGIN:VTODO") == 2
    assert moved.index("RECURRENCE-ID;VALUE=DATE:20270208") < moved.index("RRULE:FREQ=WEEKLY")
    assert "DUE;VALUE=DATE:20270209" in moved
    assert moved.count("UID:davboard-privat-moved") == 2
