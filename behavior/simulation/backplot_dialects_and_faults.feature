@simulation @backplot
Feature: Standalone Backplot Extended G-Code Dialects and Comprehensive Fault Diagnostics
  As a CNC Machinist
  I want standalone G-code backplot to interpret vertical-plane arcs, absolute arc centers, spot and chip-break canned cycles, multi-tool changes, and header metadata hints while reporting clear line-numbered diagnostics for every syntax, modal, safety, or file-size fault
  So that complex third-party G-code programs verify accurately and unsafe or malformed programs are caught before reaching the mill

  @ignore
  Scenario: Standalone backplot simulates vertical-plane arcs, absolute arc centers, spot and chip-break canned cycles, multi-tool changes, and header stock and tool hints cleanly
    Given an external G-code file exercising vertical-plane arcs, absolute arc centers, spot and chip-break canned cycles, multi-tool changes, and header metadata hints
    When I open the external G-code file in standalone backplot mode
    And I run standalone volumetric stock simulation against auto-sized raw stock
    Then the standalone backplot loader parses header stock and tool hints and simulates every tool change, canned cycle, and arc plane accurately
    And standalone stock simulation removes material along the programmed cutting passes
    And standalone G-code verification reports zero critical crashes or collisions

  @ignore
  Scenario: Standalone backplot surfaces explicit line-numbered diagnostics for syntax, modal, safety, and oversized-file faults
    Given an external G-code file exercising syntax errors, unclosed comments, non-finite numbers, unknown codes, zero feedrate, spindle-off cuts, invalid canned cycles, mid-program work offset switches, block delete, machine retracts, tool-length offsets, and ambiguous dwells
    And gcode-oversized-file on disk
    When I open the external G-code file in standalone backplot mode
    And I attempt to open the invalid file
    Then the G-code loader surfaces explicit line-numbered diagnostics for every syntax, modal, and safety fault class
    And attempting to open rejects the gcode-oversized-file with a clear error
