@simulation @backplot
Feature: Standalone Backplot Extended G-Code Dialects and Comprehensive Fault Diagnostics
  As a CNC Machinist
  I want standalone G-code backplot to interpret vertical-plane arcs, absolute arc centers, spot and chip-break canned cycles, multi-tool changes, and header metadata hints while reporting clear line-numbered diagnostics for every syntax, modal, safety, or file-size fault
  So that complex third-party G-code programs verify accurately and unsafe or malformed programs are caught before reaching the mill

  Scenario: Standalone backplot simulates vertical-plane arcs, absolute arc centers, spot and chip-break canned cycles, multi-tool changes, and header stock and tool hints cleanly
    Given an external G-code file exercising vertical-plane arcs, absolute arc centers, spot and chip-break canned cycles, multi-tool changes, and header metadata hints
    When I open the external G-code file in standalone backplot mode
    And I run standalone volumetric stock simulation against auto-sized raw stock
    Then the standalone backplot loader parses header stock and tool hints and simulates every tool change, canned cycle, and arc plane accurately
    And standalone stock simulation removes material along the programmed cutting passes
    And standalone G-code verification reports zero critical crashes or collisions

  Scenario: Standalone backplot surfaces line-numbered syntax diagnostics for malformed tokens, unclosed comments, non-finite numbers, and unknown codes
    Given an external G-code file with syntax errors, unclosed comments, non-finite numbers, and unknown codes
    When I open the external G-code file in standalone backplot mode
    Then the G-code loader surfaces explicit line-numbered diagnostics for every expected parse fault

  Scenario: Standalone backplot surfaces line-numbered modal and safety diagnostics for spindle-off cuts, zero feedrate, work offset switches, block delete, tool-length offsets, machine retracts, and ambiguous dwells
    Given an external G-code file with spindle-off cuts, zero feedrate, work offset switches, block delete, tool-length offsets, machine retracts, and ambiguous dwells
    When I open the external G-code file in standalone backplot mode
    Then the G-code loader surfaces explicit line-numbered diagnostics for every expected parse fault

  Scenario: Standalone backplot rejects an oversized external G-code file exceeding the safety size ceiling
    Given gcode-oversized-file on disk
    When I attempt to open the invalid file
    Then attempting to open rejects the gcode-oversized-file with a clear error
