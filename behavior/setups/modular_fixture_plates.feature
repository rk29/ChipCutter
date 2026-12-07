@setups @workholding @fixture-plate
Feature: Modular Fixture Plates, Dowel-Pin Flips, and Probed-Pin WCS
  As a CNC Machinist
  I want to mount workpieces on metric or imperial modular fixture plates with grid-snapped dowel pins and low-profile clamps, run a vise-to-fixture-plate dowel flip workflow, and reference probed dowel-pin datums in my setup and G-code headers
  So that two-sided parts stay accurately registered across 180-degree flips without fixture crashes or manual coordinate math

  Scenario: Modular fixture plate grid snapping, slot validation, and collision protection
    Given a setup with a 3D part model mounted on raw stock for fixture-plate workholding
    When I add a modular fixture plate with grid-snapped dowel pins and low-profile bolt-down clamps
    And I attempt to place a dowel pin on a threaded hole and a clamp on a reamed hole
    And I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then misplaced dowel pins on threaded holes and clamps on reamed holes are rejected
    And valid grid-snapped pins and clamps pass fixture-plate slot validation
    And generated toolpaths stay clear of the modular fixture plate hardware
    And stock simulation reports zero critical crashes or gouges

  Scenario: Vise-to-fixture-plate dowel flip workflow with localized facing and perimeter tabs
    Given a setup with a rough-stock 3D part model ready for a two-sided fixture-plate flip
    When I run the vise-to-fixture-plate dowel flip wizard with generated plate preset, flip axis, pin count, and clamp count
    And I validate the project
    And I generate toolpaths for the setup
    And I run stock simulation across all setups
    Then project validation succeeds with zero errors
    And the wizard aligns grid-spaced dowel pins and clamps across the 180-degree flip
    And the wizard prepares vise dowel pre-boring, localized Setup 1 facing, and perimeter holding tabs
    And all three setups simulate with 180-degree stock carryover from Setup 1 to Setup 2
    And stock simulation reports zero critical crashes or gouges

  Scenario: Probed dowel-pin WCS origin and setup-sheet G-code header callouts
    Given a setup with a 3D part model mounted on a modular fixture plate with a named reference dowel pin
    When I anchor the setup work coordinate system to the reference dowel pin with a stock top Z datum
    And I generate toolpaths for the setup
    And I post G-code for the setup
    And I anchor the setup work coordinate system to the reference dowel pin with a plate top Z datum
    And I generate toolpaths for the setup
    And I post G-code for the setup
    Then the resolved work coordinate system places the reference dowel pin at XY zero with shifted part coordinates matching each Z datum
    And the posted G-code includes GRBL-safe setup-sheet datum callouts for both Z datums
    And the posted G-code emits shifted toolpath coordinates matching the probed pin datum

  Scenario: Part-center WCS with probed reference-pin XY offset and opt-in probe macro header
    Given a setup with a 3D part model mounted on a modular fixture plate with a named reference dowel pin
    When I keep the setup work coordinate system at stock center with the opt-in probe macro header enabled
    And I generate toolpaths for the setup
    And I post fixture-plate G-code for the GRBL controller
    And I post fixture-plate G-code for the LinuxCNC controller
    Then setup inspection reports the exact XY offset from the probed reference pin to the work coordinate system origin and part center
    And posted GRBL G-code headers report the pin-to-origin XY offset and opt-in probe macro within controller line-length limits
    And posted LinuxCNC G-code headers report the pin-to-origin XY offset and opt-in probe macro
