@simulation @backplot
Feature: Standalone External G-Code Backplot and Crash Verification
  As a CNC Machinist
  I want to open external G-code files in ChipCutter, run standalone volumetric stock simulation and crash verification with optional reference part and tool geometry, and inspect line-numbered diagnostics interactively
  So that I can verify third-party or hand-edited G-code for rapid crashes, gouges, holder collisions, and syntax errors before running it on my machine

  Scenario: Opening a valid external G-code file runs standalone volumetric stock simulation against auto-sized stock with zero crashes
    Given an external G-code file containing a valid multi-pass cutting program
    When I open the external G-code file in standalone backplot mode
    And I run standalone volumetric stock simulation against auto-sized raw stock
    Then standalone stock simulation removes material along the programmed cutting passes
    And standalone G-code verification reports zero critical crashes or collisions

  Scenario: Standalone G-code verification detects a rapid traverse plunging into uncut stock and reports the exact offending line number
    Given an external G-code file containing a rapid traverse plunging into uncut stock
    When I open the external G-code file in standalone backplot mode
    And I run standalone volumetric stock simulation against auto-sized raw stock
    Then standalone G-code verification reports a critical rapid-crash diagnostic
    And the rapid-crash diagnostic reports the exact offending G-code line number

  Scenario: Standalone G-code verification detects a target part gouge against a reference 3D model and reports the exact offending line number
    Given an external G-code file containing a cutting pass that encroaches into a reference 3D part model
    And the reference 3D part model is attached for standalone verification
    When I open the external G-code file in standalone backplot mode
    And I run standalone volumetric stock simulation against auto-sized raw stock
    Then standalone G-code verification reports a critical target-part-gouge diagnostic
    And the target-part-gouge diagnostic reports the exact offending G-code line number

  Scenario Outline: Standalone G-code verification detects <hazard> with its exact offending line number
    Given an external G-code file containing a <hazard> hazard
    And configured cutter geometry with finite flute length, stickout, and tool holder dimensions
    When I open the external G-code file in standalone backplot mode
    And I run standalone volumetric stock simulation against auto-sized raw stock
    Then standalone G-code verification reports a <hazard> diagnostic on its exact offending G-code line

    Examples:
      | hazard                |
      | flute-reach           |
      | tool-holder-collision |
      | unsafe-plunge         |

  Scenario Outline: Standalone G-code verification backplots a <dialect> program with positive material removal and zero crashes
    Given a valid <dialect> external G-code program
    When I open the external G-code file in standalone backplot mode
    And I run standalone volumetric stock simulation against auto-sized raw stock
    Then the <dialect> program resolves its expected unit and axis system with positive material removal
    And standalone G-code verification reports zero critical crashes or collisions

    Examples:
      | dialect         |
      | imperial-inch   |
      | circular-arcs   |
      | canned-drilling |
      | 4th-axis-rotary |

  Scenario Outline: Opening external G-code with <fault> surfaces explicit line-numbered error diagnostics
    Given an external G-code file containing a <fault> fault
    When I open the external G-code file in standalone backplot mode
    Then the G-code loader reports an error diagnostic for every <fault> line

    Examples:
      | fault                       |
      | unsupported-controller-code |
      | malformed-arc-geometry      |

  Scenario: Selecting a crash diagnostic in standalone backplot mode synchronizes the 3D cutter and highlights the diagnostic line
    Given an open desktop workspace
    And standalone backplot mode has loaded an external G-code file with verification diagnostics
    When I select a crash diagnostic in standalone backplot mode
    Then the 3D viewport simulation cutter position synchronizes to the selected diagnostic move
    And the active G-code line is highlighted to match the selected crash diagnostic

  Scenario: Picking a G-code line in standalone backplot mode synchronizes the 3D cutter and highlights the picked line
    Given an open desktop workspace
    And standalone backplot mode has loaded an external G-code file with verification diagnostics
    When I pick another G-code line in standalone backplot mode
    Then the 3D viewport simulation cutter position synchronizes to the picked G-code line move
    And the active G-code line is highlighted to match the picked G-code line
