@simulation @metrology
Feature: Simulation Timeline Playback Transitions, Cancellation, and Shaped-Cutter Finish Heatmaps
  As a CNC Machinist
  I want to scrub into M6 tool-change lift/lower and G4 dwell windows, single-step forward and backward, jump to the next operation, restore earlier stock checkpoints, cancel an in-flight simulation without corrupting prior setup state, and inspect finish-estimate heatmaps across specialty cutter shapes
  So that playback diagnostics and predicted surface finish stay responsive and accurate across multi-tool setups

  Scenario: Scrubbing into the first half of an M6 tool-change window reports tool lift with outgoing tool metadata
    Given a multi-tool simulation timeline with an M6 tool change
    When I perform the scrub-tool-change-lift playback action
    Then timeline playback reports M6 tool-change lift metadata with raised tool tip Z

  Scenario: Scrubbing into the second half of an M6 tool-change window reports tool lower with incoming tool metadata
    Given a multi-tool simulation timeline with an M6 tool change
    When I perform the scrub-tool-change-lower playback action
    Then timeline playback reports M6 tool-change lower metadata for the incoming tool

  Scenario: Scrubbing into a G4 dwell interval reports dwell state at zero feedrate
    Given a multi-operation simulation timeline containing a G4 spot-drill dwell
    When I perform the scrub-dwell playback action
    Then timeline playback reports G4 dwell state with zero commanded feedrate

  Scenario: Stepping the simulation timeline forward advances the active motion segment
    Given a multi-tool simulation timeline with an M6 tool change
    When I perform the step-forward playback action
    Then timeline playback advances the active segment index by 1

  Scenario: Stepping the simulation timeline backward returns to the preceding motion segment
    Given a multi-tool simulation timeline with an M6 tool change
    When I perform the step-backward playback action
    Then timeline playback steps back the active segment index by 1

  Scenario: Jumping to the next operation advances playback to the second operation start timestamp
    Given a multi-tool simulation timeline with an M6 tool change
    When I perform the jump-next-operation playback action
    Then timeline playback lands on the second operation start timestamp

  Scenario: Restoring an earlier simulation checkpoint after reaching the end increases remaining stock volume
    Given a multi-tool simulation timeline with an M6 tool change
    When I perform the restore-earlier-checkpoint playback action
    Then the restored stock checkpoint volume lies strictly between final and raw stock volume

  Scenario: Cancelling an in-flight stock simulation reports cancelled status and preserves prior setup state
    Given a pocketed-plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And toolpaths have been generated for the setup
    And a baseline setup stock simulation has completed without surface finish analysis
    When I run stock simulation with cancellation requested
    Then the stock simulation cancellation reports cancelled status and preserves prior setup state

  Scenario Outline: Surface finish-estimate heatmap evaluates finite cusp and cutting speed for a <cutter> cutter
    Given a finish-heatmap test setup using a <cutter> cutter
    When I enable surface cutting-speed and finish analysis for stock simulation
    And I run stock simulation
    Then stock simulation reports finite surface finish metrics for the <cutter> cutter

    Examples:
      | cutter       |
      | tapered-ball |
      | bull-nose    |
      | lollipop     |
      | chamfer      |
