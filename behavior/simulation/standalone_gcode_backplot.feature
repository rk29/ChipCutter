@simulation @backplot
Feature: Standalone External G-Code Backplot and Crash Verification
  As a CNC Machinist
  I want to open external G-code files in ChipCutter, run standalone volumetric stock simulation and crash verification with optional reference part and tool geometry, and inspect line-numbered diagnostics interactively
  So that I can verify third-party or hand-edited G-code for rapid crashes, gouges, holder collisions, and syntax errors before running it on my machine

  @ignore
  Scenario: Opening a valid external G-code file runs standalone volumetric stock simulation against auto-sized stock with zero crashes
    Given an external G-code file containing a valid multi-pass cutting program
    When I open the external G-code file in standalone backplot mode
    And I run standalone volumetric stock simulation against auto-sized raw stock
    Then standalone stock simulation removes material along the programmed cutting passes
    And standalone G-code verification reports zero critical crashes or collisions

  @ignore
  Scenario: Standalone G-code verification detects a rapid traverse plunging into uncut stock and reports the exact offending line number
    Given an external G-code file containing a rapid traverse plunging into uncut stock
    When I open the external G-code file in standalone backplot mode
    And I run standalone volumetric stock simulation against auto-sized raw stock
    Then standalone G-code verification reports a critical rapid-crash diagnostic
    And the rapid-crash diagnostic reports the exact offending G-code line number

  @ignore
  Scenario: Standalone G-code verification detects a target part gouge against a reference 3D model and reports the exact offending line number
    Given an external G-code file containing a cutting pass that encroaches into a reference 3D part model
    And the reference 3D part model is attached for standalone verification
    When I open the external G-code file in standalone backplot mode
    And I run standalone volumetric stock simulation against auto-sized raw stock
    Then standalone G-code verification reports a critical target-part-gouge diagnostic
    And the target-part-gouge diagnostic reports the exact offending G-code line number

  @ignore
  Scenario: Standalone G-code verification detects flute-length reach violations, holder collisions, and unsafe vertical plunges with offending line numbers
    Given an external G-code file containing a deep cut, a holder intrusion, and an unsafe vertical plunge
    And configured cutter geometry with finite flute length, stickout, and tool holder dimensions
    When I open the external G-code file in standalone backplot mode
    And I run standalone volumetric stock simulation against auto-sized raw stock
    Then standalone G-code verification reports flute-reach, tool-holder-collision, and unsafe-plunge diagnostics
    And every reported hazard diagnostic identifies its exact offending G-code line number

  @ignore
  Scenario: Standalone G-code verification accurately backplots imperial inch, circular arc, canned drilling, and 4th-axis rotary programs without false positives
    Given valid external G-code programs covering imperial inch units, circular arcs, canned drilling cycles, and 4th-axis rotary machining
    When I run standalone volumetric stock simulation across each external G-code program
    Then each program backplots its programmed geometry accurately in the active unit and axis system
    And standalone G-code verification reports zero critical crashes or collisions for every valid program

  @ignore
  Scenario: Opening external G-code with unsupported controller codes or malformed arc geometry surfaces explicit line-numbered diagnostics
    Given an external G-code file containing unsupported controller codes and malformed arc geometry
    When I open the external G-code file in standalone backplot mode
    Then the G-code loader surfaces explicit line-numbered diagnostics for every unsupported code and malformed arc
    And no unsupported code or malformed arc is silently ignored

  @ignore
  Scenario: Selecting a crash diagnostic or G-code line in standalone backplot mode synchronizes the 3D cutter position and highlights the active line
    Given an open desktop workspace
    And standalone backplot mode has loaded an external G-code file with verification diagnostics
    When I select a crash diagnostic and pick another G-code line in standalone backplot mode
    Then the 3D viewport simulation cutter position synchronizes to the selected move
    And the active G-code line is highlighted to match the selected diagnostic and move
