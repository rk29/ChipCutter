@cam @lifecycle @feed-optimization @advisor
Feature: Operation Lifecycle, Feedrate Optimization, and Machinability Advisor
  As a CNC Machinist
  I want suppressed operations excluded from generation and posting, upstream edits to flag downstream rest operations out of date, feedrate optimization to slow only high-engagement cuts, and the Machinability Advisor to flag and fix critical hazards
  So that shop-floor programs stay safe, consistent, and free of tool-breaking cutting parameters

  Scenario: Suppressing an operation excludes it from generation and posting, while editing an upstream roughing operation flags downstream rest operations out of date
    Given a setup containing an upstream roughing operation, a downstream rest machining operation, and an additional milling operation with generated toolpaths
    When I suppress the additional operation, regenerate toolpaths, and post G-code for the setup
    And I edit the upstream roughing operation parameters
    Then the suppressed operation is excluded from both generated toolpaths and posted G-code
    And both the edited roughing operation and the downstream rest machining operation are flagged out of date

  Scenario: Engagement-aware feedrate optimization slows cutting moves into concave arcs and sharp corners without altering rapids, plunges, or canned drill cycles
    Given a setup containing a pocket operation with sharp corners and tight concave arcs alongside a canned drill cycle operation
    When I generate toolpaths with engagement-aware feedrate optimization enabled and compare against unoptimized toolpaths
    Then cutting moves entering sharp corners and concave arcs slow down below the nominal feedrate
    And rapid moves, plunge moves, and canned drill cycles remain completely unaltered

  Scenario: The Machinability Advisor flags critical cutting hazards against workpiece material and machine limits, and applying its recommended fix resolves the hazard
    Given a setup targeting a low-power desktop machine profile and a metal workpiece material with an overly aggressive cutting operation
    When I run the Machinability Advisor and apply the recommended fix for the critical hazard
    Then the initial Machinability Advisor report flags a critical cutting hazard with a recommended fix
    And re-running the Machinability Advisor after applying the fix resolves that critical hazard
