# Native guide gallery

Use the [kit’s local NSH setup](../README.md). From the kit directory run

```sh
python3 -B playground/launch.py gallery/Guide.tsx
bash gallery/smoke.sh
python3 -B playground/launch.py gallery/Guide.tsx --interactive
```

The first command checks the SDK pin, types and playground scenarios.
The second runs gallery tests against a temporary copy of that same harness.
The last opens the native preview. The playground supplies fictitious schedules
and simulated actions. No provider, account or player is needed.

## Find what follows Workshop while Cedar keeps playing

Press **Cedar 1**, then **Down** in the playground toolbar. Look for ▶ on
Cedar, the focus ring on Glasshouse 2 and ✓ on Summit 3. The card shows
what follows Workshop. Press the card to simulate Options in the status line.
Press **Pin channel** to move the check to Glasshouse without tuning.
**Unpin** clears it. The pin belongs to this preview session and follows the
numbered channel across fixture changes. Press a channel name to simulate tuning.

- **Theme** switches light and dark. **Size** cycles compact landscape,
  portrait and TV. The ruler expands from 60 to 90 minutes on TV.
- **+30 min** advances the schedule. **Now** returns to the starting time.
- **Last** reveals the final station. Playing reads “Off page” when the
  playing channel leaves the nine supplied rows. **First** brings Cedar back.
- **Cover** hides the controls. Toggle it again to resume. **Data** cycles
  through empty, degraded, large and generated listings. Try **Restore**
  on empty data or inspect the muted, disabled second tile in degraded data.
