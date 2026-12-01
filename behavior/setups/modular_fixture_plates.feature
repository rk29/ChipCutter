@setups @workholding @fixture-plate
Feature: Modular Fixture Plates, Dowel-Pin Flips, and Probed-Pin WCS
  As a CNC Machinist
  I want to mount workpieces on metric or imperial modular fixture plates with grid-snapped dowel pins and low-profile clamps, run a vise-to-fixture-plate dowel flip workflow, and reference probed dowel-pin datums in my setup and G-code headers
  So that two-sided parts stay accurately registered across 180-degree flips without fixture crashes or manual coordinate math

  Scenario: Modular fixture plate grid snapping, slot validation, and collision protection
    Given a setup with a 3D part model mounted on raw stock for fixture-plate workholding
    When I add a modular fixture plate with grid-snapped dowel pins and low-profile bolt-down clamps and test incompatible hole placement
    Then misplaced dowel pins on threaded holes and clamps on reamed holes are rejected
    And valid grid-snapped pins and clamps pass slot validation and stay protected by toolpath collision checking and rapid lifting

  Scenario: Vise-to-fixture-plate dowel flip workflow with localized facing and perimeter tabs
    Given a setup with a rough-stock 3D part model ready for a two-sided fixture-plate flip
    When I run the vise-to-fixture-plate dowel flip wizard with generated plate preset, flip axis, pin count, and clamp count
    Then the wizard prepares vise dowel pre-boring spaced by an exact integer multiple of the plate pitch alongside localized Setup 1 facing and perimeter holding tabs
    And simulating all three setups with 180-degree stock carryover completes with zero fixture collisions and zero rapid-into-stock crashes

  Scenario: Probed dowel-pin WCS origin and setup-sheet G-code header callouts
    Given a setup with a 3D part model mounted on a modular fixture plate with a named reference dowel pin
    When I anchor the setup work coordinate system to the reference dowel pin across stock top and plate top Z datums and post G-code
    Then the resolved work coordinate system places the reference dowel pin at XY zero with shifted part coordinates matching each Z datum
    And the posted G-code includes GRBL-safe setup-sheet datum callouts and shifted toolpath coordinates

  Scenario: Part-center WCS with probed reference-pin XY offset and opt-in probe macro header
    Given a setup with a 3D part model mounted on a modular fixture plate with a named reference dowel pin
    When I keep the setup work coordinate system at stock center while enabling the opt-in probe macro header and post G-code for GRBL and LinuxCNC
    Then setup inspection reports the exact XY offset from the probed reference pin to the work coordinate system origin and part center
    And posted GRBL and LinuxCNC G-code headers report the pin-to-origin XY offset and opt-in probe macro within controller line-length limits
